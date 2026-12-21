#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the guarded auth commands are introduced in the next implementation task"
    )
)]
#![cfg_attr(
    test,
    allow(
        dead_code,
        reason = "the complete auth API is exercised across this task and the next command-wiring task"
    )
)]

use super::{
    account::{
        AccountCapabilities, AccountEntitlement, AccountProfile, AccountSnapshot, AccountState,
        PhoneLoginCodeResult, PhoneLoginCodeStatus,
    },
    cache::{AccountEpoch, OpaqueAccountScope, ACCOUNT_CACHE_KIND},
    clock::Clock,
    entitlement::normalize_account_entitlement,
    oauth::{parse_callback, OAuthCallback, OAuthLaunch, OAuthLoginProvider},
    transport::QqTransport,
    QQMusicError,
};
#[cfg(test)]
use super::{
    account::{EntitlementTier, MembershipState},
    transport::{RedirectMode, RetryClass, TransportRequest, TransportResponse},
};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
#[cfg(test)]
use reqwest::StatusCode;
use reqwest::{
    header::{self, HeaderMap, HeaderValue},
    Url,
};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::json;
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex as StdMutex,
    },
    time::Duration,
};
use subtle::ConstantTimeEq;
#[cfg(test)]
use tokio::sync::Notify;
use tokio::sync::{mpsc, oneshot, Mutex, RwLock};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
#[cfg(test)]
use yaqmc_provider_api::AudioQuality;
use yaqmc_provider_api::{
    PlaybackEpochClock, ProviderCacheMutation, ProviderStorage, ProviderStorageError,
    SpawnBlockingCredentialStore,
};

use crate::qmapi::cgi::{map_phone_login_error, map_qmapi_error};

pub(crate) const ACTIVE_SESSION: &str = "qqmusic-session";
pub(crate) const STAGING_SESSION: &str = "qqmusic-session-staging";
const MIN_POLL_INTERVAL_MS: u64 = 1_500;
const MAX_ATTEMPT_MS: u64 = 5 * 60 * 1_000;
const DEFAULT_QR_LIFETIME_MS: u64 = 2 * 60 * 1_000;
pub(crate) const FALLBACK_SESSION_LIFETIME_MS: u64 = 24 * 60 * 60 * 1_000;
const OWNER_LEASE_MS: u64 = 7_000;
const MAX_QR_BYTES: usize = 256 * 1_024;
const SESSION_VERSION: u8 = 1;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionRecord {
    pub(crate) version: u8,
    pub(crate) uin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) encrypted_uin: Option<String>,
    pub(crate) cookie_header: String,
    pub(crate) expires_at_ms: u64,
    pub(crate) account_cache_scope: OpaqueAccountScope,
    // Carry the complete login result to credential-v2 without duplicating its
    // refresh secrets in the legacy session or public account snapshots.
    #[serde(skip)]
    pub(crate) login_credential: Option<Value>,
}

pub(crate) struct AuthenticatedAccountContext {
    pub(crate) session: SessionRecord,
    pub(crate) epoch: AccountEpoch,
    pub(crate) cancellation: CancellationToken,
    pub(crate) auth_revision: u64,
    pub(crate) profile: AccountProfile,
    pub(crate) entitlement: AccountEntitlement,
}

pub(crate) struct AuthChallenge {
    qr_bytes: Vec<u8>,
    mime_type: String,
    poll_secret: String,
    expires_at_ms: u64,
    mobile_launch_url: Option<String>,
    // Polls consume this attempt's worker; they never reconnect MQTT.
    mobile_worker: Option<Arc<MobileAuthWorker>>,
}

impl AuthChallenge {
    fn poll_copy(&self) -> Self {
        Self {
            qr_bytes: Vec::new(),
            mime_type: String::new(),
            poll_secret: self.poll_secret.clone(),
            expires_at_ms: self.expires_at_ms,
            mobile_launch_url: self.mobile_launch_url.clone(),
            mobile_worker: self.mobile_worker.clone(),
        }
    }
}

pub(crate) enum AuthPollResult {
    WaitingForScan,
    WaitingForConfirmation,
    Confirmed(SessionRecord),
    Expired,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PhoneAuthCodeOutcome {
    Sent,
    CaptchaRequired { security_url: Option<String> },
    FrequencyLimited,
}

struct MobileAuthWorker {
    // Generated locally, unrelated to QR identifiers or credentials.
    tag: String,
    events: Mutex<mpsc::Receiver<Result<AuthPollResult, QQMusicError>>>,
}

type MobileLoginObserver = Arc<dyn Fn(qqmusic_api::modules::login::MobileLoginEvent) + Send + Sync>;

impl MobileAuthWorker {
    async fn start<F, Fut>(
        cancellation: CancellationToken,
        lifetime: Duration,
        clock: Arc<dyn Clock>,
        run: F,
    ) -> Result<Arc<Self>, QQMusicError>
    where
        F: FnOnce(MobileLoginObserver) -> Fut + Send + 'static,
        Fut: std::future::Future<
                Output = Result<
                    Vec<qqmusic_api::models::login::QRLoginResult>,
                    qqmusic_api::QmError,
                >,
            > + Send
            + 'static,
    {
        use qqmusic_api::modules::login::MobileLoginEvent;

        let tag = random_opaque_id();
        let started = Instant::now();
        let (events_tx, events_rx) = mpsc::channel(8);
        let (ready_tx, ready_rx) = oneshot::channel();
        let ready = Arc::new(StdMutex::new(Some(ready_tx)));
        let observed_ready = ready.clone();
        let observed_events = events_tx.clone();
        let observed_tag = tag.clone();
        let observer: MobileLoginObserver = Arc::new(move |event| {
            let (stage, code) = match event {
                MobileLoginEvent::Connected => ("mqtt-connected", None),
                MobileLoginEvent::Subscribed => ("mqtt-subscribed", None),
                MobileLoginEvent::Scanned => ("qr-scanned", None),
                MobileLoginEvent::CredentialsParsed => ("credentials-parsed", None),
                MobileLoginEvent::Exchanging => ("credential-exchange-started", None),
                MobileLoginEvent::Exchanged => ("credential-exchange-completed", None),
                MobileLoginEvent::Refused => ("explicit-refusal", None),
                MobileLoginEvent::Expired => ("qr-expired", None),
                MobileLoginEvent::Failure { code } => ("upstream-failure", code),
            };
            tracing::info!(
                target: "qqmusic.auth", attempt_tag = %observed_tag, qr_tag = %observed_tag,
                stage, business_code = code, elapsed_ms = started.elapsed().as_millis() as u64,
                reconnect_count = 0, credential_committed = false,
                "mobile login transport progress"
            );
            if event == MobileLoginEvent::Subscribed {
                if let Some(sender) = observed_ready
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    let _ = sender.send(Ok(()));
                }
            }
            if event == MobileLoginEvent::Scanned {
                // Progress may coalesce; the terminal result below is always delivered.
                let _ = observed_events.try_send(Ok(AuthPollResult::WaitingForConfirmation));
            }
        });
        let worker_cancellation = cancellation.clone();
        let worker_tag = tag.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                biased;
                _ = worker_cancellation.cancelled() => Err(QQMusicError::Cancelled),
                result = tokio::time::timeout(lifetime, run(observer)) => match result {
                    Ok(result) => result
                        .map_err(crate::qmapi::cgi::map_qmapi_error)
                        .and_then(|events| mobile_terminal_result(events, clock.now_ms())),
                    Err(_) => Ok(AuthPollResult::Expired),
                },
            };
            tracing::info!(
                target: "qqmusic.auth", attempt_tag = %worker_tag, qr_tag = %worker_tag,
                stage = "mqtt-worker-finished", error_code = result.as_ref().err().map(QQMusicError::code),
                elapsed_ms = started.elapsed().as_millis() as u64, reconnect_count = 0,
                credential_committed = false, "mobile login worker finished"
            );
            let pending_ready = ready.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(sender) = pending_ready {
                // No actionable QR is returned without both CONNACK and SUBACK.
                let error = match result {
                    Err(error) => error,
                    Ok(AuthPollResult::Expired) => QQMusicError::Timeout,
                    Ok(_) => QQMusicError::Protocol,
                };
                let _ = sender.send(Err(error));
            } else {
                let _ = events_tx.send(result).await;
            }
        });
        tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            ready = ready_rx => ready.map_err(|_| QQMusicError::Protocol)??,
        }
        Ok(Arc::new(Self {
            tag,
            events: Mutex::new(events_rx),
        }))
    }

    async fn next(&self, cancellation: CancellationToken) -> Result<AuthPollResult, QQMusicError> {
        let mut events = self.events.lock().await;
        tokio::select! {
            biased;
            _ = cancellation.cancelled() => Err(QQMusicError::Cancelled),
            result = events.recv() => result.unwrap_or(Err(QQMusicError::Protocol)),
        }
    }
}

fn mobile_terminal_result(
    mut events: Vec<qqmusic_api::models::login::QRLoginResult>,
    now_ms: u64,
) -> Result<AuthPollResult, QQMusicError> {
    use qqmusic_api::models::login::QRCodeLoginEvents;
    let result = events.pop().ok_or(QQMusicError::MalformedResponse)?;
    match result.event {
        QRCodeLoginEvents::Timeout => Ok(AuthPollResult::Expired),
        QRCodeLoginEvents::Refuse => Ok(AuthPollResult::Rejected),
        QRCodeLoginEvents::Done => {
            let credential = result.credential.ok_or(QQMusicError::MalformedResponse)?;
            Ok(AuthPollResult::Confirmed(
                crate::qmapi::credential::session_from_login_credential(&credential, now_ms)?,
            ))
        }
        // An ended stream without a terminal event is neither a poll nor a refusal.
        QRCodeLoginEvents::Scan | QRCodeLoginEvents::Conf => Err(QQMusicError::Protocol),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthChallengeMode {
    DesktopQr,
    MobileApp,
}

#[derive(Clone, PartialEq)]
pub(crate) struct ValidatedAccount {
    pub(crate) profile: AccountProfile,
    pub(crate) entitlement: AccountEntitlement,
    pub(crate) encrypted_uin: Option<String>,
}

#[async_trait]
pub(crate) trait QQMusicAuthProtocol: Send + Sync {
    async fn create_challenge(
        &self,
        cancellation: CancellationToken,
    ) -> Result<AuthChallenge, QQMusicError>;

    async fn create_mobile_challenge(
        &self,
        _cancellation: CancellationToken,
    ) -> Result<AuthChallenge, QQMusicError> {
        Err(QQMusicError::UnsupportedOperation)
    }

    async fn send_phone_login_code(
        &self,
        _phone: &str,
        _country_code: u32,
        _cancellation: CancellationToken,
    ) -> Result<PhoneAuthCodeOutcome, QQMusicError> {
        Err(QQMusicError::UnsupportedOperation)
    }

    async fn complete_phone_login(
        &self,
        _phone: &str,
        _auth_code: &str,
        _cancellation: CancellationToken,
    ) -> Result<SessionRecord, QQMusicError> {
        Err(QQMusicError::UnsupportedOperation)
    }

    async fn poll_challenge(
        &self,
        challenge: &AuthChallenge,
        cancellation: CancellationToken,
    ) -> Result<AuthPollResult, QQMusicError>;

    async fn exchange_oauth_code(
        &self,
        provider: OAuthLoginProvider,
        code: &str,
        cancellation: CancellationToken,
    ) -> Result<SessionRecord, QQMusicError>;

    async fn validate_session(
        &self,
        session: &SessionRecord,
        cancellation: CancellationToken,
    ) -> Result<ValidatedAccount, QQMusicError>;

    async fn refresh_credential(
        &self,
        credential: qqmusic_api::Credential,
        cancellation: CancellationToken,
    ) -> Result<qqmusic_api::Credential, QQMusicError> {
        crate::qmapi::credential::refresh_credential(credential, cancellation).await
    }
}

pub(crate) struct TransportQQMusicAuthProtocol {
    transport: Arc<dyn QqTransport>,
    clock: Arc<dyn Clock>,
}

impl TransportQQMusicAuthProtocol {
    pub(crate) fn new(transport: Arc<dyn QqTransport>, clock: Arc<dyn Clock>) -> Self {
        Self { transport, clock }
    }

    /// Library client whose HTTP goes through the host transport.
    ///
    /// The label identifies the provider phase for tracing and tests; the
    /// library still selects the endpoint, method and wire contract.
    fn login_client(&self, operation: &'static str) -> qqmusic_api::Client {
        self.login_client_for_platform(operation, qqmusic_api::Platform::Web)
    }

    fn login_client_for_platform(
        &self,
        operation: &'static str,
        platform: qqmusic_api::Platform,
    ) -> qqmusic_api::Client {
        qqmusic_api::Client::new_with_transport(
            None,
            Some(platform),
            Arc::new(super::transport::qmapi_bridge::HostTransport {
                inner: Arc::clone(&self.transport),
                operation,
                response_shape: "qq-login-flow",
            }),
        )
    }

    fn session_from_oauth_session(session: qqmusic_api::auth::OAuthSession) -> SessionRecord {
        let login_credential = serde_json::to_value(&session.credential).ok();
        SessionRecord {
            version: SESSION_VERSION,
            uin: session.credential.str_musicid(),
            encrypted_uin: Some(session.credential.encrypt_uin)
                .filter(|value| !value.trim().is_empty()),
            cookie_header: session.cookie_header,
            expires_at_ms: session.expires_at_ms,
            account_cache_scope: OpaqueAccountScope::generate(),
            login_credential,
        }
    }

    async fn fetch_entitlement(
        &self,
        session: &SessionRecord,
        cancellation: CancellationToken,
    ) -> Result<AccountEntitlement, QQMusicError> {
        if cancellation.is_cancelled() {
            return Err(QQMusicError::Cancelled);
        }
        let client = self.login_client("auth.entitlement.validate");
        crate::qmapi::entitlement::fetch_account_entitlement_with_client(
            Some(&client),
            session,
            cancellation,
        )
        .await
    }

    async fn exchange_code(
        &self,
        provider: OAuthLoginProvider,
        code: &str,
        cancellation: CancellationToken,
    ) -> Result<SessionRecord, QQMusicError> {
        let client = self.login_client(match provider {
            OAuthLoginProvider::Qq => "auth.qq.exchange",
            OAuthLoginProvider::Wechat => "auth.wechat.exchange",
        });
        let session = qqmusic_api::auth::exchange_oauth_code(
            &client,
            qqmusic_api::auth::OAuthExchange {
                provider: provider.qm_api_provider(),
                code,
                gtk: None,
                cookie_header: "",
                now_ms: self.clock.now_ms(),
            },
            cancellation,
        )
        .await
        .map_err(map_qmapi_error)?;
        Ok(Self::session_from_oauth_session(session))
    }
}

#[async_trait]
impl QQMusicAuthProtocol for TransportQQMusicAuthProtocol {
    async fn create_challenge(
        &self,
        cancellation: CancellationToken,
    ) -> Result<AuthChallenge, QQMusicError> {
        let client = self.login_client("auth.qq.create");
        let challenge =
            qqmusic_api::auth::create_desktop_qr(&client, self.clock.now_ms(), cancellation)
                .await
                .map_err(map_qmapi_error)?;
        // `qm-api-rs` owns the request and its bounds; re-check the returned
        // challenge before the host may render or persist it.
        if challenge.image.is_empty()
            || challenge.image.len() > MAX_QR_BYTES
            || normalize_image_mime(&challenge.mime_type).is_none()
            || challenge.qrsig.is_empty()
        {
            return Err(QQMusicError::MalformedResponse);
        }
        Ok(AuthChallenge {
            qr_bytes: challenge.image,
            mime_type: challenge.mime_type,
            poll_secret: challenge.qrsig,
            expires_at_ms: challenge.expires_at_ms,
            mobile_launch_url: None,
            mobile_worker: None,
        })
    }

    async fn create_mobile_challenge(
        &self,
        cancellation: CancellationToken,
    ) -> Result<AuthChallenge, QQMusicError> {
        use qqmusic_api::{models::login::QRLoginType, Platform};

        if cancellation.is_cancelled() {
            return Err(QQMusicError::Cancelled);
        }
        // The desktop QR is scanned with the QQ Music app, but it must be
        // created and exchanged under the official Windows client profile so
        // the server issues a PC login session instead of a mobile one.
        let client = crate::qmapi::qmapi_client_with(None, Some(Platform::Desktop))
            .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let qr = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            result = client.login.get_qrcode(QRLoginType::Pc) => {
                result.map_err(crate::qmapi::cgi::map_qmapi_error)?
            }
        };
        if qr.data.is_empty()
            || qr.data.len() > MAX_QR_BYTES
            || qr.identifier.is_empty()
            || qr.identifier.len() > 512
            || qr.identifier.bytes().any(|byte| byte.is_ascii_control())
        {
            return Err(QQMusicError::MalformedResponse);
        }
        let mime_type = normalize_image_mime(&qr.mimetype)
            .ok_or(QQMusicError::MalformedResponse)?
            .to_owned();
        // The library owns the QQ page and the identifier encoding; the host only
        // forwards the resulting deep link to the system browser.
        let launch_url = qqmusic_api::auth::mobile_qr_launch_url(&qr.identifier)
            .map_err(crate::qmapi::cgi::map_qmapi_error)?;
        let expires_at_ms = self.clock.now_ms().saturating_add(DEFAULT_QR_LIFETIME_MS);
        let subscribed_qr = qr.clone();
        let mobile_worker = MobileAuthWorker::start(
            cancellation,
            Duration::from_millis(DEFAULT_QR_LIFETIME_MS),
            self.clock.clone(),
            move |observer| async move {
                client
                    .login
                    .checking_mobile_qrcode_observed(
                        &subscribed_qr,
                        Duration::from_millis(DEFAULT_QR_LIFETIME_MS),
                        observer,
                    )
                    .await
            },
        )
        .await?;
        Ok(AuthChallenge {
            qr_bytes: qr.data,
            mime_type,
            poll_secret: qr.identifier,
            expires_at_ms,
            mobile_launch_url: Some(launch_url),
            mobile_worker: Some(mobile_worker),
        })
    }

    async fn poll_challenge(
        &self,
        challenge: &AuthChallenge,
        cancellation: CancellationToken,
    ) -> Result<AuthPollResult, QQMusicError> {
        if challenge.mobile_launch_url.is_some() {
            return challenge
                .mobile_worker
                .as_ref()
                .ok_or(QQMusicError::Protocol)?
                .next(cancellation)
                .await;
        }
        let client = self.login_client("auth.qq.poll");
        let polled = qqmusic_api::auth::poll_desktop_qr(
            &client,
            &challenge.poll_secret,
            self.clock.now_ms(),
            cancellation,
        )
        .await
        .map_err(map_qmapi_error)?;
        Ok(match polled {
            qqmusic_api::auth::DesktopQrPoll::WaitingForScan => AuthPollResult::WaitingForScan,
            qqmusic_api::auth::DesktopQrPoll::WaitingForConfirmation => {
                AuthPollResult::WaitingForConfirmation
            }
            qqmusic_api::auth::DesktopQrPoll::Expired => AuthPollResult::Expired,
            qqmusic_api::auth::DesktopQrPoll::Rejected => AuthPollResult::Rejected,
            qqmusic_api::auth::DesktopQrPoll::Confirmed(session) => {
                AuthPollResult::Confirmed(Self::session_from_oauth_session(*session))
            }
        })
    }

    async fn exchange_oauth_code(
        &self,
        provider: OAuthLoginProvider,
        code: &str,
        cancellation: CancellationToken,
    ) -> Result<SessionRecord, QQMusicError> {
        self.exchange_code(provider, code, cancellation).await
    }

    async fn send_phone_login_code(
        &self,
        phone: &str,
        country_code: u32,
        cancellation: CancellationToken,
    ) -> Result<PhoneAuthCodeOutcome, QQMusicError> {
        use qqmusic_api::models::login::PhoneLoginEvents;

        if cancellation.is_cancelled() {
            return Err(QQMusicError::Cancelled);
        }
        let client =
            self.login_client_for_platform("auth.phone.send-code", qqmusic_api::Platform::Android);
        let country_code = i64::from(country_code);
        let result = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            result = client.login.send_authcode(phone, false, country_code) => {
                result.map_err(map_phone_login_error)?
            }
        };
        match result.event {
            PhoneLoginEvents::Send => Ok(PhoneAuthCodeOutcome::Sent),
            PhoneLoginEvents::Captcha => Ok(PhoneAuthCodeOutcome::CaptchaRequired {
                security_url: result.info,
            }),
            PhoneLoginEvents::Frequency => Ok(PhoneAuthCodeOutcome::FrequencyLimited),
        }
    }

    async fn complete_phone_login(
        &self,
        phone: &str,
        auth_code: &str,
        cancellation: CancellationToken,
    ) -> Result<SessionRecord, QQMusicError> {
        if cancellation.is_cancelled() {
            return Err(QQMusicError::Cancelled);
        }
        let client =
            self.login_client_for_platform("auth.phone.authorize", qqmusic_api::Platform::Android);
        let credential = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            result = client.login.phone_authorize(phone, false, auth_code) => {
                result.map_err(map_phone_login_error)?
            }
        };
        crate::qmapi::credential::session_from_login_credential(&credential, self.clock.now_ms())
    }

    async fn validate_session(
        &self,
        session: &SessionRecord,
        cancellation: CancellationToken,
    ) -> Result<ValidatedAccount, QQMusicError> {
        if session.version != SESSION_VERSION
            || session.uin.is_empty()
            || session.cookie_header.is_empty()
            || session.expires_at_ms <= self.clock.now_ms()
        {
            return Err(QQMusicError::AuthenticationExpired);
        }
        let client = self.login_client("auth.session.validate");
        let profile =
            crate::qmapi::auth::fetch_profile(Some(&client), session, cancellation.clone()).await?;
        let entitlement = match self.fetch_entitlement(session, cancellation).await {
            Ok(entitlement) => entitlement,
            Err(QQMusicError::Cancelled) => return Err(QQMusicError::Cancelled),
            Err(_) => normalize_account_entitlement(&Value::Null),
        };

        Ok(ValidatedAccount {
            profile: AccountProfile {
                avatar_url: profile.avatar_url,
                nickname: profile.nickname,
                masked_identity: mask_identity(&session.uin),
            },
            entitlement,
            encrypted_uin: profile
                .encrypted_uin
                .or_else(|| session.encrypted_uin.clone()),
        })
    }
}

struct ActiveAttempt {
    attempt_id: String,
    owner_lease_id: String,
    owner_lease_ms: u64,
    generation: u64,
    owner_deadline: Instant,
    expires_at_ms: u64,
    poll_after_ms: u64,
    challenge: Option<AuthChallenge>,
    oauth: Option<OAuthAttempt>,
    phone: Option<PhoneAttempt>,
    cancellation: CancellationToken,
}

struct PhoneAttempt {
    phone: String,
    completing: bool,
}

struct OAuthAttempt {
    provider: OAuthLoginProvider,
    state: String,
    deadline: Instant,
    completing: bool,
}

struct OwnerSignal {
    attempt_id: String,
    generation: u64,
    cancellation: CancellationToken,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LifecycleBoundary {
    CandidateValidated,
    BeforeStagingSave,
    AfterStagingSave,
    AfterStagingReadback,
    AfterStagedValidation,
    BeforeActiveSave,
    AfterActiveSave,
    AfterActiveReadback,
    AfterStagingDelete,
    BeforePublish,
    RestoreActiveLoaded,
    RestoreValidated,
    RestoreBeforePublish,
}

struct CredentialRollbackSnapshot {
    legacy: Option<String>,
    v2: Option<String>,
}

fn merge_restore_errors(primary: QQMusicError, legacy: QQMusicError) -> QQMusicError {
    if matches!(primary, QQMusicError::Cancelled | QQMusicError::Storage) {
        return primary;
    }
    if matches!(legacy, QQMusicError::Cancelled | QQMusicError::Storage) {
        return legacy;
    }
    if legacy.retryable() {
        return legacy;
    }
    if primary.retryable() {
        return primary;
    }
    let primary_is_authoritative_rejection = matches!(
        primary,
        QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected
    );
    let legacy_is_authoritative_rejection = matches!(
        legacy,
        QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected
    );
    if primary_is_authoritative_rejection && !legacy_is_authoritative_rejection {
        legacy
    } else {
        primary
    }
}

#[cfg(test)]
struct LifecycleBarrier {
    boundary: LifecycleBoundary,
    entered: Notify,
    release: Notify,
}

pub(crate) struct QQMusicAuthService {
    protocol: Arc<dyn QQMusicAuthProtocol>,
    credentials: SpawnBlockingCredentialStore,
    clock: Arc<dyn Clock>,
    storage: Arc<dyn ProviderStorage>,
    snapshot: RwLock<AccountSnapshot>,
    active_session: RwLock<Option<SessionRecord>>,
    active_attempt: Mutex<Option<ActiveAttempt>>,
    owner_signal: StdMutex<Option<OwnerSignal>>,
    lifecycle: Mutex<()>,
    revalidation: Mutex<()>,
    generation: AtomicU64,
    generation_token: StdMutex<CancellationToken>,
    playback_epoch: Arc<PlaybackEpochClock>,
    #[cfg(test)]
    lifecycle_barrier: StdMutex<Option<Arc<LifecycleBarrier>>>,
}

impl QQMusicAuthService {
    pub(crate) fn new(
        protocol: Arc<dyn QQMusicAuthProtocol>,
        credentials: SpawnBlockingCredentialStore,
        clock: Arc<dyn Clock>,
        storage: Arc<dyn ProviderStorage>,
    ) -> Self {
        Self {
            protocol,
            credentials,
            clock,
            storage,
            snapshot: RwLock::new(AccountSnapshot {
                account: AccountState::Guest {
                    profile: (),
                    entitlement: (),
                },
                revision: 0,
                capabilities: guest_capabilities(),
            }),
            active_session: RwLock::new(None),
            active_attempt: Mutex::new(None),
            owner_signal: StdMutex::new(None),
            lifecycle: Mutex::new(()),
            revalidation: Mutex::new(()),
            generation: AtomicU64::new(0),
            generation_token: StdMutex::new(CancellationToken::new()),
            playback_epoch: Arc::new(PlaybackEpochClock::default()),
            #[cfg(test)]
            lifecycle_barrier: StdMutex::new(None),
        }
    }

    pub(crate) async fn snapshot(&self) -> AccountSnapshot {
        self.snapshot.read().await.clone()
    }

    pub(crate) async fn revalidate(&self) -> Result<AccountSnapshot, QQMusicError> {
        let (generation, cancellation) = self.capture_generation();
        let _revalidation = self.revalidation.lock().await;
        self.ensure_generation_current(generation)?;
        let lifecycle = self.lifecycle.lock().await;
        self.ensure_generation_current(generation)?;
        let active_session = { self.active_session.read().await.clone() };
        let mut session = match active_session {
            Some(session) => session,
            None => {
                let snapshot = self.snapshot().await;
                let retry_restore = matches!(
                    &snapshot.account,
                    AccountState::SecureStoreUnavailable { .. }
                        | AccountState::NetworkError {
                            attempt_id: None,
                            ..
                        }
                );
                drop(lifecycle);
                return if retry_restore {
                    self.restore_for_generation(Some(generation)).await
                } else {
                    Ok(snapshot)
                };
            }
        };
        let snapshot = self.snapshot.read().await.clone();
        if !matches!(snapshot.account, AccountState::Authenticated { .. }) {
            return Ok(snapshot);
        }
        let epoch = AccountEpoch {
            generation,
            scope: session.account_cache_scope.clone(),
        };
        let now_ms = self.clock.now_ms();
        let mut renewed = false;
        if session.expires_at_ms <= now_ms {
            match self
                .load_primary_session(Some(&session), false, cancellation.clone())
                .await
            {
                Ok(Some(candidate)) => {
                    session = candidate;
                    renewed = true;
                }
                Ok(None)
                | Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                }
                Err(error) => return Err(error),
            }
            // Cookie-only logins still need an online check, not a local logout.
            if session.expires_at_ms <= now_ms {
                session.expires_at_ms = now_ms.saturating_add(FALLBACK_SESSION_LIFETIME_MS);
                renewed = true;
            }
        }
        self.ensure_current(&epoch).await?;
        // A credential renewal writes to secure storage and must stay under the
        // lifecycle lock. The ordinary validation request does not need it.
        drop(lifecycle);
        let validated = match self
            .protocol
            .validate_session(&session, cancellation.clone())
            .await
        {
            Ok(validated) => validated,
            Err(QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected) => {
                let renewal_lifecycle = self.lifecycle.lock().await;
                self.ensure_current(&epoch).await?;
                // Renew an upstream-rejected key before asking for another login,
                // including revocations that precede the recorded local expiry.
                match self
                    .load_primary_session(Some(&session), true, cancellation.clone())
                    .await
                {
                    Ok(Some(candidate)) => {
                        session = candidate;
                        renewed = true;
                    }
                    Ok(None)
                    | Err(
                        QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected,
                    ) => {}
                    Err(error) => return Err(error),
                }
                // A single edge/CDN response must not evict a durable login. Confirm an
                // explicit authentication rejection once through the independent safe-read
                // request before changing the account state.
                match self.protocol.validate_session(&session, cancellation).await {
                    Ok(validated) => validated,
                    Err(
                        confirmed @ (QQMusicError::AuthenticationExpired
                        | QQMusicError::AuthorizationRejected),
                    ) => {
                        drop(renewal_lifecycle);
                        self.require_reauthentication_if_current(&epoch).await?;
                        return Err(confirmed);
                    }
                    Err(other) => return Err(other),
                }
            }
            Err(error) => return Err(error),
        };
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_current(&epoch).await?;
        if renewed {
            self.persist_revalidated_session(&mut session).await?;
            self.ensure_current(&epoch).await?;
        }
        *self.active_session.write().await = Some(session);
        self.clear_account_cache_for(&epoch.scope)?;
        if !self
            .publish_authenticated_if_current(generation, validated)
            .await
        {
            return Err(QQMusicError::Cancelled);
        }
        Ok(self.snapshot().await)
    }

    pub(crate) fn playback_epoch_clock(&self) -> Arc<PlaybackEpochClock> {
        Arc::clone(&self.playback_epoch)
    }

    fn clear_account_cache_for(&self, scope: &OpaqueAccountScope) -> Result<(), QQMusicError> {
        self.storage
            .apply_provider_cache_batch(&[ProviderCacheMutation::DeleteKindPrefix {
                kind: ACCOUNT_CACHE_KIND.to_owned(),
                prefix: super::cache::AccountCache::scope_prefix(scope),
            }])
            .map_err(|_| QQMusicError::Storage)
    }

    async fn persist_credential_v2(&self, session: &SessionRecord) -> Result<(), QQMusicError> {
        crate::qmapi::credential::persist_v2(&self.credentials, session).await
    }

    async fn clear_credential_v2(&self) -> Result<(), QQMusicError> {
        crate::qmapi::credential::clear_v2(&self.credentials).await
    }

    async fn restore_credential_v2_raw(&self, prior: Option<&str>) -> bool {
        let restored = if let Some(prior) = prior {
            self.credentials
                .save(crate::qmapi::credential::CREDENTIAL_V2, prior)
                .await
        } else {
            self.credentials
                .delete(crate::qmapi::credential::CREDENTIAL_V2)
                .await
        };
        if restored.is_err() {
            return false;
        }
        match (
            prior,
            self.credentials
                .load(crate::qmapi::credential::CREDENTIAL_V2)
                .await,
        ) {
            (Some(expected), Ok(Some(actual))) => constant_time_equivalent(expected, &actual),
            (None, Ok(None)) => true,
            _ => false,
        }
    }

    async fn load_primary_session(
        &self,
        legacy: Option<&SessionRecord>,
        force_refresh: bool,
        cancellation: CancellationToken,
    ) -> Result<Option<SessionRecord>, QQMusicError> {
        crate::qmapi::credential::load_primary_session_v2_with_policy(
            &self.credentials,
            legacy,
            self.clock.now_ms(),
            force_refresh,
            |_| {},
            |credential| self.protocol.refresh_credential(credential, cancellation),
        )
        .await
    }

    async fn persist_revalidated_session(
        &self,
        session: &mut SessionRecord,
    ) -> Result<(), QQMusicError> {
        let prior = CredentialRollbackSnapshot {
            legacy: self
                .credentials
                .load(ACTIVE_SESSION)
                .await
                .map_err(|_| QQMusicError::Storage)?,
            v2: self
                .credentials
                .load(crate::qmapi::credential::CREDENTIAL_V2)
                .await
                .map_err(|_| QQMusicError::Storage)?,
        };
        let result = async {
            session.account_cache_scope = crate::qmapi::credential::persist_validated_v2(
                &self.credentials,
                session,
                self.clock.now_ms(),
            )
            .await?;
            let serialized = serde_json::to_string(session).map_err(|_| QQMusicError::Protocol)?;
            self.credentials
                .save(ACTIVE_SESSION, &serialized)
                .await
                .map_err(|_| QQMusicError::Storage)?;
            match self.credentials.load(ACTIVE_SESSION).await {
                Ok(Some(actual)) if constant_time_equivalent(&actual, &serialized) => Ok(()),
                _ => Err(QQMusicError::Storage),
            }
        }
        .await;
        if result.is_err() && !self.restore_credential_slots(&prior).await {
            return Err(QQMusicError::Storage);
        }
        result
    }

    async fn restore_credential_slots(&self, prior: &CredentialRollbackSnapshot) -> bool {
        let legacy_restore = if let Some(prior) = prior.legacy.as_deref() {
            self.credentials.save(ACTIVE_SESSION, prior).await
        } else {
            self.credentials.delete(ACTIVE_SESSION).await
        };
        let v2_restored = self.restore_credential_v2_raw(prior.v2.as_deref()).await;
        let legacy = self.credentials.load(ACTIVE_SESSION).await;
        let legacy_restored = match (prior.legacy.as_deref(), legacy) {
            (Some(expected), Ok(Some(actual))) => constant_time_equivalent(expected, &actual),
            (None, Ok(None)) => true,
            _ => false,
        };
        legacy_restore.is_ok() && legacy_restored && v2_restored
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) async fn current_session(&self) -> Option<SessionRecord> {
        self.active_session.read().await.clone()
    }

    /// 当前账号的昵称; 未登录或昵称为空时返回 `None`.
    pub(crate) async fn current_account_nickname(&self) -> Option<String> {
        match &self.snapshot.read().await.account {
            AccountState::Authenticated { profile, .. } => {
                let nickname = profile.nickname.trim().to_owned();
                (!nickname.is_empty()).then_some(nickname)
            }
            _ => None,
        }
    }

    pub(crate) async fn capture_account_context(
        &self,
    ) -> Result<AuthenticatedAccountContext, QQMusicError> {
        let _lifecycle = self.lifecycle.lock().await;
        let (generation, cancellation) = self.capture_generation();
        self.ensure_generation_current(generation)?;
        let session = self
            .active_session
            .read()
            .await
            .clone()
            .ok_or(QQMusicError::AuthenticationExpired)?;
        // The timestamp is a refresh/revalidation lease. Only an upstream response can prove
        // the encrypted credential is no longer usable; the periodic revalidator renews it.
        let snapshot = self.snapshot.read().await.clone();
        let (profile, entitlement) = match snapshot.account {
            AccountState::Authenticated {
                profile,
                entitlement,
            } => (profile, entitlement),
            _ => return Err(QQMusicError::AuthenticationExpired),
        };
        let epoch = AccountEpoch {
            generation,
            scope: session.account_cache_scope.clone(),
        };
        self.ensure_current(&epoch).await?;
        Ok(AuthenticatedAccountContext {
            session,
            epoch,
            cancellation,
            auth_revision: snapshot.revision,
            profile,
            entitlement,
        })
    }

    pub(crate) async fn ensure_current(&self, epoch: &AccountEpoch) -> Result<(), QQMusicError> {
        self.ensure_generation_current(epoch.generation)?;
        let session = self.active_session.read().await;
        if session
            .as_ref()
            .is_some_and(|current| current.account_cache_scope == epoch.scope)
        {
            Ok(())
        } else {
            Err(QQMusicError::Cancelled)
        }
    }

    pub(crate) async fn commit_account_cache_if_current<T, F>(
        &self,
        epoch: &AccountEpoch,
        commit: F,
    ) -> Result<T, QQMusicError>
    where
        F: FnOnce() -> Result<T, ProviderStorageError>,
    {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_current(epoch).await?;
        let value = commit().map_err(|_| QQMusicError::Storage)?;
        self.ensure_current(epoch).await?;
        Ok(value)
    }

    pub(crate) async fn require_reauthentication_if_current(
        &self,
        epoch: &AccountEpoch,
    ) -> Result<(), QQMusicError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_current(epoch).await?;
        let (profile, entitlement) = match self.snapshot.read().await.account.clone() {
            AccountState::Authenticated {
                profile,
                entitlement,
            } => (Some(profile), Some(entitlement)),
            _ => return Err(QQMusicError::Cancelled),
        };
        let (generation, _) = self.begin_generation().await;
        let active = self.credentials.delete(ACTIVE_SESSION).await;
        let v2 = self.clear_credential_v2().await;
        let account_cache = self.clear_account_cache_for(&epoch.scope);
        *self.active_session.write().await = None;
        self.playback_epoch.replace(None);
        if !self
            .publish_if_current(
                generation,
                AccountState::ReauthenticationRequired {
                    profile,
                    entitlement,
                },
            )
            .await
        {
            return Err(QQMusicError::Cancelled);
        }
        if active.is_err() || v2.is_err() || account_cache.is_err() {
            return Err(QQMusicError::Storage);
        }
        Ok(())
    }

    pub(crate) async fn start(self: &Arc<Self>) -> Result<AccountSnapshot, QQMusicError> {
        self.start_with_mode(AuthChallengeMode::DesktopQr)
            .await
            .map(|(snapshot, _)| snapshot)
    }

    pub(crate) async fn start_mobile(self: &Arc<Self>) -> Result<AccountSnapshot, QQMusicError> {
        self.start_with_mode(AuthChallengeMode::MobileApp)
            .await
            .map(|(snapshot, _)| snapshot)
    }

    pub(crate) async fn send_phone_login_code(
        self: &Arc<Self>,
        phone: &str,
        country_code: u32,
    ) -> Result<PhoneLoginCodeResult, QQMusicError> {
        let phone = normalize_phone_number(phone)?;
        validate_country_code(country_code)?;

        let (generation, cancellation) = self.begin_generation().await;
        let attempt_id = random_opaque_id();
        let owner_lease_id = random_opaque_id();
        let poll_after_ms = MIN_POLL_INTERVAL_MS;
        let expires_at_ms = self.clock.now_ms().saturating_add(MAX_ATTEMPT_MS);
        self.install_owner_signal(OwnerSignal {
            attempt_id: attempt_id.clone(),
            generation,
            cancellation: cancellation.clone(),
        });
        {
            let mut active = self.active_attempt.lock().await;
            if !self.is_current(generation) || cancellation.is_cancelled() {
                self.clear_owner_signal(&attempt_id);
                return Err(QQMusicError::Cancelled);
            }
            if let Some(previous) = active.take() {
                previous.cancellation.cancel();
            }
            *active = Some(ActiveAttempt {
                attempt_id: attempt_id.clone(),
                owner_lease_id: owner_lease_id.clone(),
                owner_lease_ms: MAX_ATTEMPT_MS,
                generation,
                owner_deadline: Instant::now() + Duration::from_millis(MAX_ATTEMPT_MS),
                expires_at_ms,
                poll_after_ms,
                challenge: None,
                oauth: None,
                phone: Some(PhoneAttempt {
                    phone: phone.clone(),
                    completing: false,
                }),
                cancellation: cancellation.clone(),
            });
        }
        if !self
            .publish_if_current(
                generation,
                AccountState::StartingLogin {
                    attempt_id: attempt_id.clone(),
                    owner_lease_id: owner_lease_id.clone(),
                    poll_after_ms,
                    profile: (),
                    entitlement: (),
                },
            )
            .await
        {
            self.take_attempt(generation, &attempt_id, true).await;
            return Err(QQMusicError::Cancelled);
        }

        let outcome = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Err(QQMusicError::Cancelled),
            result = self
                .protocol
                .send_phone_login_code(&phone, country_code, cancellation.clone()) => result,
        };
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                if self.is_current(generation) {
                    self.finish_attempt_with_error(generation, &attempt_id, &error)
                        .await;
                }
                return Err(error);
            }
        };

        match outcome {
            PhoneAuthCodeOutcome::Sent => {
                if !self
                    .publish_if_current(
                        generation,
                        AccountState::WaitingForConfirmation {
                            attempt_id: attempt_id.clone(),
                            owner_lease_id,
                            expires_at_ms,
                            poll_after_ms,
                            profile: (),
                            entitlement: (),
                        },
                    )
                    .await
                {
                    self.take_attempt(generation, &attempt_id, true).await;
                    return Err(QQMusicError::Cancelled);
                }
                let weak = Arc::downgrade(self);
                let watched_attempt = attempt_id.clone();
                tokio::spawn(async move {
                    if let Some(service) = weak.upgrade() {
                        service
                            .phone_attempt_expiry_loop(generation, watched_attempt)
                            .await;
                    }
                });
                tracing::info!(
                    target: "qqmusic.auth",
                    attempt_tag = %attempt_id,
                    generation,
                    stage = "phone-code-sent",
                    credential_committed = false,
                    "phone login code accepted"
                );
                Ok(PhoneLoginCodeResult {
                    status: PhoneLoginCodeStatus::Sent,
                    attempt_id: Some(attempt_id),
                    security_url: None,
                    expires_at_ms: Some(expires_at_ms),
                })
            }
            PhoneAuthCodeOutcome::CaptchaRequired { security_url } => {
                let security_url = match security_url
                    .as_deref()
                    .map(validate_phone_security_url)
                    .transpose()
                {
                    Ok(security_url) => security_url,
                    Err(error) => {
                        self.finish_attempt_with_error(generation, &attempt_id, &error)
                            .await;
                        return Err(error);
                    }
                };
                self.finish_attempt(generation, &attempt_id, guest_state())
                    .await;
                Ok(PhoneLoginCodeResult {
                    status: PhoneLoginCodeStatus::CaptchaRequired,
                    attempt_id: None,
                    security_url,
                    expires_at_ms: None,
                })
            }
            PhoneAuthCodeOutcome::FrequencyLimited => {
                self.finish_attempt(generation, &attempt_id, guest_state())
                    .await;
                Ok(PhoneLoginCodeResult {
                    status: PhoneLoginCodeStatus::FrequencyLimited,
                    attempt_id: None,
                    security_url: None,
                    expires_at_ms: None,
                })
            }
        }
    }

    pub(crate) async fn complete_phone_login(
        &self,
        attempt_id: &str,
        auth_code: &str,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let auth_code = normalize_phone_auth_code(auth_code)?;
        let (generation, cancellation, phone) = {
            let mut active = self.active_attempt.lock().await;
            let current = active
                .as_mut()
                .filter(|current| {
                    current.attempt_id == attempt_id
                        && self.is_current(current.generation)
                        && !current.cancellation.is_cancelled()
                })
                .ok_or(QQMusicError::Cancelled)?;
            let phone = current.phone.as_mut().ok_or(QQMusicError::Protocol)?;
            if phone.completing {
                return Err(QQMusicError::MutationInProgress);
            }
            phone.completing = true;
            (
                current.generation,
                current.cancellation.clone(),
                phone.phone.clone(),
            )
        };

        let session = match tokio::select! {
            biased;
            _ = cancellation.cancelled() => Err(QQMusicError::Cancelled),
            result = self
                .protocol
                .complete_phone_login(&phone, &auth_code, cancellation.clone()) => result,
        } {
            Ok(session) => session,
            Err(error) => {
                if should_retry_phone_attempt(&error) {
                    self.reset_phone_completing(generation, attempt_id).await;
                } else if self.is_current(generation) {
                    self.finish_attempt_with_error(generation, attempt_id, &error)
                        .await;
                }
                return Err(error);
            }
        };

        if !self.take_attempt(generation, attempt_id, false).await {
            return Err(QQMusicError::Cancelled);
        }
        let promotion = self
            .promote_session_observed(generation, cancellation, session, Some(attempt_id))
            .await;
        self.clear_owner_signal(attempt_id);
        if let Err(error) = &promotion {
            if self.is_current(generation)
                && self.snapshot().await.state_name() != "secure-store-unavailable"
            {
                self.publish_if_current(generation, error_state(attempt_id, error))
                    .await;
            }
        }
        promotion
    }

    async fn reset_phone_completing(&self, generation: u64, attempt_id: &str) {
        let mut active = self.active_attempt.lock().await;
        if let Some(current) = active.as_mut().filter(|current| {
            current.generation == generation
                && current.attempt_id == attempt_id
                && self.is_current(generation)
        }) {
            if let Some(phone) = current.phone.as_mut() {
                phone.completing = false;
            }
        }
    }

    async fn phone_attempt_expiry_loop(self: Arc<Self>, generation: u64, attempt_id: String) {
        let (cancellation, expires_at_ms) = {
            let active = self.active_attempt.lock().await;
            let Some(current) = active.as_ref().filter(|current| {
                current.generation == generation
                    && current.attempt_id == attempt_id
                    && current.phone.is_some()
                    && self.is_current(generation)
            }) else {
                return;
            };
            (current.cancellation.clone(), current.expires_at_ms)
        };
        let remaining_ms = expires_at_ms.saturating_sub(self.clock.now_ms());
        tokio::select! {
            biased;
            _ = cancellation.cancelled() => {}
            _ = tokio::time::sleep(Duration::from_millis(remaining_ms)) => {
                self.finish_attempt(
                    generation,
                    &attempt_id,
                    AccountState::Expired {
                        attempt_id: Some(attempt_id.clone()),
                        profile: (),
                        entitlement: (),
                    },
                )
                .await;
            }
        }
    }

    async fn start_with_mode(
        self: &Arc<Self>,
        mode: AuthChallengeMode,
    ) -> Result<(AccountSnapshot, Option<String>), QQMusicError> {
        let (generation, cancellation) = self.begin_generation().await;
        let attempt_id = random_opaque_id();
        let owner_lease_id = random_opaque_id();
        // Android can freeze a phone app while QQ Music/TIM owns the foreground. Keep the
        // app-handoff attempt alive until its already-bounded QR expiry instead of making
        // correctness depend on a seven-second renderer/native heartbeat.
        let owner_lease_ms = if mode == AuthChallengeMode::MobileApp {
            MAX_ATTEMPT_MS
        } else {
            OWNER_LEASE_MS
        };
        let poll_after_ms = MIN_POLL_INTERVAL_MS;
        self.install_owner_signal(OwnerSignal {
            attempt_id: attempt_id.clone(),
            generation,
            cancellation: cancellation.clone(),
        });
        {
            let mut active = self.active_attempt.lock().await;
            if !self.is_current(generation) || cancellation.is_cancelled() {
                self.clear_owner_signal(&attempt_id);
                return Err(QQMusicError::Cancelled);
            }
            if let Some(previous) = active.take() {
                previous.cancellation.cancel();
            }
            *active = Some(ActiveAttempt {
                attempt_id: attempt_id.clone(),
                owner_lease_id: owner_lease_id.clone(),
                owner_lease_ms,
                generation,
                owner_deadline: Instant::now() + Duration::from_millis(owner_lease_ms),
                expires_at_ms: self.clock.now_ms().saturating_add(MAX_ATTEMPT_MS),
                poll_after_ms,
                challenge: None,
                oauth: None,
                phone: None,
                cancellation: cancellation.clone(),
            });
        }
        if !self
            .publish_if_current(
                generation,
                AccountState::StartingLogin {
                    attempt_id: attempt_id.clone(),
                    owner_lease_id: owner_lease_id.clone(),
                    poll_after_ms,
                    profile: (),
                    entitlement: (),
                },
            )
            .await
        {
            self.take_attempt(generation, &attempt_id, true).await;
            return Err(QQMusicError::Cancelled);
        }

        let challenge_result = match mode {
            AuthChallengeMode::DesktopQr => {
                self.protocol.create_challenge(cancellation.clone()).await
            }
            AuthChallengeMode::MobileApp => {
                self.protocol
                    .create_mobile_challenge(cancellation.clone())
                    .await
            }
        };
        let mut challenge = match challenge_result {
            Ok(challenge) => challenge,
            Err(error) => {
                if self.is_current(generation) {
                    self.finish_attempt_with_error(generation, &attempt_id, &error)
                        .await;
                }
                return Err(error);
            }
        };
        if let Err(error) = validate_challenge(&challenge) {
            if self.is_current(generation) {
                self.finish_attempt_with_error(generation, &attempt_id, &error)
                    .await;
            }
            return Err(error);
        }
        challenge.mime_type = normalize_image_mime(&challenge.mime_type)
            .ok_or(QQMusicError::MalformedResponse)?
            .to_owned();
        if !self.is_current(generation) || cancellation.is_cancelled() {
            return Err(QQMusicError::Cancelled);
        }
        let expires_at_ms = challenge
            .expires_at_ms
            .min(self.clock.now_ms().saturating_add(MAX_ATTEMPT_MS));
        if expires_at_ms <= self.clock.now_ms() {
            let error = QQMusicError::MalformedResponse;
            self.finish_attempt_with_error(generation, &attempt_id, &error)
                .await;
            return Err(error);
        }
        let image = format!(
            "data:{};base64,{}",
            challenge.mime_type,
            BASE64.encode(&challenge.qr_bytes)
        );
        let mobile_launch_url = challenge.mobile_launch_url.clone();
        if let Some(worker) = &challenge.mobile_worker {
            tracing::info!(target: "qqmusic.auth", attempt_tag = %worker.tag, qr_tag = %worker.tag,
                generation, stage = "qr-published", mqtt_connected = true, mqtt_subscribed = true,
                credential_committed = false, "subscribed QR bound to account attempt");
        }
        {
            let mut active = self.active_attempt.lock().await;
            let Some(current) = active.as_mut().filter(|current| {
                current.generation == generation && current.attempt_id == attempt_id
            }) else {
                return Err(QQMusicError::Cancelled);
            };
            current.expires_at_ms = expires_at_ms;
            current.owner_deadline = Instant::now() + Duration::from_millis(current.owner_lease_ms);
            current.challenge = Some(challenge);
        }
        if !self
            .publish_if_current(
                generation,
                AccountState::WaitingForScan {
                    attempt_id: attempt_id.clone(),
                    owner_lease_id,
                    qr_image_data_uri: image,
                    expires_at_ms,
                    poll_after_ms,
                    launch_url: mobile_launch_url.clone(),
                    profile: (),
                    entitlement: (),
                },
            )
            .await
        {
            self.take_attempt(generation, &attempt_id, true).await;
            return Err(QQMusicError::Cancelled);
        }
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            if let Some(service) = weak.upgrade() {
                service.poll_loop(generation, attempt_id).await;
            }
        });
        Ok((self.snapshot().await, mobile_launch_url))
    }

    pub(crate) async fn oauth_provider(&self, attempt_id: &str) -> Option<OAuthLoginProvider> {
        self.active_attempt
            .lock()
            .await
            .as_ref()
            .and_then(|current| {
                (current.attempt_id == attempt_id)
                    .then(|| current.oauth.as_ref().map(|oauth| oauth.provider))
                    .flatten()
            })
    }

    pub(crate) async fn start_oauth(
        self: &Arc<Self>,
        provider: OAuthLoginProvider,
    ) -> Result<OAuthLaunch, QQMusicError> {
        let state = random_opaque_id();
        let authorization_url = provider.authorization_url(&state)?;
        let mobile_authorization_url = provider.mobile_authorization_url(&state)?;
        let callback_matcher_url = provider.callback_matcher_url(&state)?;
        let (generation, cancellation) = self.begin_generation().await;
        let attempt_id = random_opaque_id();
        let owner_lease_id = random_opaque_id();
        let poll_after_ms = MIN_POLL_INTERVAL_MS;
        let expires_at_ms = self.clock.now_ms().saturating_add(MAX_ATTEMPT_MS);
        self.install_owner_signal(OwnerSignal {
            attempt_id: attempt_id.clone(),
            generation,
            cancellation: cancellation.clone(),
        });
        {
            let mut active = self.active_attempt.lock().await;
            if !self.is_current(generation) || cancellation.is_cancelled() {
                self.clear_owner_signal(&attempt_id);
                return Err(QQMusicError::Cancelled);
            }
            if let Some(previous) = active.take() {
                previous.cancellation.cancel();
            }
            *active = Some(ActiveAttempt {
                attempt_id: attempt_id.clone(),
                owner_lease_id: owner_lease_id.clone(),
                owner_lease_ms: OWNER_LEASE_MS,
                generation,
                owner_deadline: Instant::now() + Duration::from_millis(OWNER_LEASE_MS),
                expires_at_ms,
                poll_after_ms,
                challenge: None,
                oauth: Some(OAuthAttempt {
                    provider,
                    state,
                    deadline: Instant::now() + Duration::from_millis(MAX_ATTEMPT_MS),
                    completing: false,
                }),
                phone: None,
                cancellation: cancellation.clone(),
            });
        }
        if !self
            .publish_if_current(
                generation,
                AccountState::WaitingForConfirmation {
                    attempt_id: attempt_id.clone(),
                    owner_lease_id,
                    expires_at_ms,
                    poll_after_ms,
                    profile: (),
                    entitlement: (),
                },
            )
            .await
        {
            self.take_attempt(generation, &attempt_id, true).await;
            return Err(QQMusicError::Cancelled);
        }
        let weak = Arc::downgrade(self);
        let watched_attempt = attempt_id.clone();
        tokio::spawn(async move {
            if let Some(service) = weak.upgrade() {
                service.oauth_owner_loop(generation, watched_attempt).await;
            }
        });
        Ok(OAuthLaunch {
            attempt_id,
            authorization_url,
            mobile_authorization_url,
            callback_matcher_url,
            snapshot: self.snapshot().await,
        })
    }

    pub(crate) async fn complete_oauth_callback(
        &self,
        attempt_id: &str,
        provider: OAuthLoginProvider,
        callback_url: Url,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let (generation, cancellation, expected_state) = {
            let mut active = self.active_attempt.lock().await;
            let current = active
                .as_mut()
                .filter(|current| {
                    current.attempt_id == attempt_id
                        && self.is_current(current.generation)
                        && !current.cancellation.is_cancelled()
                })
                .ok_or(QQMusicError::Cancelled)?;
            let oauth = current
                .oauth
                .as_mut()
                .filter(|oauth| oauth.provider == provider)
                .ok_or(QQMusicError::Protocol)?;
            if oauth.completing {
                return Err(QQMusicError::MutationInProgress);
            }
            oauth.completing = true;
            (
                current.generation,
                current.cancellation.clone(),
                oauth.state.clone(),
            )
        };

        let outcome = match parse_callback(provider, &callback_url, &expected_state) {
            Ok(outcome) => outcome,
            Err(error) => {
                self.finish_attempt_with_error(generation, attempt_id, &error)
                    .await;
                return Err(error);
            }
        };
        let OAuthCallback::Code(code) = outcome else {
            self.finish_attempt(
                generation,
                attempt_id,
                AccountState::Rejected {
                    attempt_id: Some(attempt_id.to_owned()),
                    profile: (),
                    entitlement: (),
                },
            )
            .await;
            return Err(QQMusicError::AuthorizationRejected);
        };
        let candidate = match self
            .protocol
            .exchange_oauth_code(provider, &code, cancellation.clone())
            .await
        {
            Ok(candidate) => candidate,
            Err(error) => {
                self.finish_attempt_with_error(generation, attempt_id, &error)
                    .await;
                return Err(error);
            }
        };
        match self
            .promote_session(generation, cancellation, candidate)
            .await
        {
            Ok(snapshot) => {
                self.take_attempt(generation, attempt_id, false).await;
                self.clear_owner_signal(attempt_id);
                Ok(snapshot)
            }
            Err(error) => {
                if self.is_current(generation)
                    && self.snapshot().await.state_name() != "secure-store-unavailable"
                {
                    self.finish_attempt_with_error(generation, attempt_id, &error)
                        .await;
                }
                Err(error)
            }
        }
    }

    pub(crate) async fn heartbeat(
        &self,
        attempt_id: &str,
        owner_lease_id: &str,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let mut active = self.active_attempt.lock().await;
        let Some(current) = active.as_mut().filter(|current| {
            current.attempt_id == attempt_id
                && current.owner_lease_id == owner_lease_id
                && self.is_current(current.generation)
                && !current.cancellation.is_cancelled()
        }) else {
            return Err(QQMusicError::Cancelled);
        };
        current.owner_deadline = Instant::now() + Duration::from_millis(current.owner_lease_ms);
        drop(active);
        Ok(self.snapshot().await)
    }

    pub(crate) async fn is_oauth_attempt(&self, attempt_id: &str) -> bool {
        self.active_attempt
            .lock()
            .await
            .as_ref()
            .is_some_and(|attempt| {
                attempt.attempt_id == attempt_id
                    && attempt.oauth.is_some()
                    && self.is_current(attempt.generation)
                    && !attempt.cancellation.is_cancelled()
            })
    }

    pub(crate) async fn cancel(&self, attempt_id: &str) -> Result<AccountSnapshot, QQMusicError> {
        let mut active = self.active_attempt.lock().await;
        let Some(current) = active.as_ref().filter(|current| {
            current.attempt_id == attempt_id && self.is_current(current.generation)
        }) else {
            return Err(QQMusicError::Cancelled);
        };
        let cancelled_attempt = current.attempt_id.clone();
        current.cancellation.cancel();
        active.take();
        drop(active);
        self.clear_owner_signal(&cancelled_attempt);
        let (generation, _) = self.begin_generation().await;
        self.publish_if_current(
            generation,
            AccountState::Cancelled {
                attempt_id: Some(cancelled_attempt),
                profile: (),
                entitlement: (),
            },
        )
        .await;
        Ok(self.snapshot().await)
    }

    pub(crate) fn has_active_owner(&self) -> bool {
        let generation = self.generation.load(Ordering::Acquire);
        self.owner_signal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|owner| {
                owner.generation == generation && !owner.cancellation.is_cancelled()
            })
    }

    fn release_login_owner(&self) -> Option<(OwnerSignal, u64)> {
        let (owner, generation) = {
            let mut generation_token = self
                .generation_token
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let current_generation = self.generation.load(Ordering::Acquire);
            let mut owner_signal = self
                .owner_signal
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let owner = owner_signal.take()?;
            owner.cancellation.cancel();
            if owner.generation != current_generation {
                return None;
            }
            let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
            generation_token.cancel();
            *generation_token = CancellationToken::new();
            (owner, generation)
        };

        Some((owner, generation))
    }

    pub(crate) fn cancel_login_owner_on_runtime(
        self: &Arc<Self>,
        reason: &'static str,
        handle: &tokio::runtime::Handle,
    ) -> bool {
        let Some((owner, generation)) = self.release_login_owner() else {
            return false;
        };
        tracing::info!(target: "qqmusic.auth", reason, "login owner was released");
        let service = Arc::clone(self);
        handle.spawn(async move {
            service
                .cleanup_owner_loss(generation, owner.attempt_id)
                .await;
        });
        true
    }

    pub(crate) async fn refresh(
        self: &Arc<Self>,
        attempt_id: Option<&str>,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let active_attempt_id = self
            .active_attempt
            .lock()
            .await
            .as_ref()
            .map(|attempt| attempt.attempt_id.clone());
        match (attempt_id, active_attempt_id.as_deref()) {
            (Some(expected), Some(active)) if expected == active => {
                self.cancel(expected).await?;
            }
            (Some(expected), None)
                if self
                    .snapshot()
                    .await
                    .attempt_id()
                    .is_some_and(|id| id == expected) => {}
            (None, None) => {}
            _ => return Err(QQMusicError::Cancelled),
        }
        self.start().await
    }

    pub(crate) async fn complete_confirmation(
        &self,
        session: SessionRecord,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let (generation, cancellation) = self.capture_generation();
        self.promote_session(generation, cancellation, session)
            .await
    }

    pub(crate) async fn restore(&self) -> Result<AccountSnapshot, QQMusicError> {
        self.restore_for_generation(None).await
    }

    async fn restore_for_generation(
        &self,
        expected_generation: Option<u64>,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let (generation, cancellation) = self.capture_generation();
        if expected_generation.is_some_and(|expected| expected != generation) {
            return Err(QQMusicError::Cancelled);
        }
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_generation_current(generation)?;
        if !self
            .publish_if_current(
                generation,
                AccountState::RestoringSession {
                    profile: (),
                    entitlement: (),
                },
            )
            .await
        {
            return Err(QQMusicError::Cancelled);
        }
        let legacy_raw = match self.credentials.load(ACTIVE_SESSION).await {
            Ok(raw) => raw,
            Err(_) => {
                self.ensure_generation_current(generation)?;
                self.publish_secure_store_unavailable_if_current(generation)
                    .await;
                return Err(QQMusicError::Storage);
            }
        };
        self.hit_lifecycle_boundary(LifecycleBoundary::RestoreActiveLoaded)
            .await;
        self.ensure_generation_current(generation)?;
        let legacy_session = legacy_raw
            .as_deref()
            .and_then(|raw| serde_json::from_str::<SessionRecord>(raw).ok());
        tracing::debug!(
            target: "qqmusic.auth",
            legacy_present = legacy_session.is_some(),
            "restore: loaded the legacy session slot"
        );
        let primary = self
            .load_primary_session(legacy_session.as_ref(), false, cancellation.clone())
            .await;
        tracing::debug!(
            target: "qqmusic.auth",
            v2_load_ok = matches!(primary, Ok(Some(_))),
            v2_missing = matches!(primary, Ok(None)),
            v2_load_error = primary.as_ref().err().map(|error| error.code()),
            "restore: credential-v2 load finished"
        );
        self.ensure_generation_current(generation)?;

        let (mut session, validated) = match primary {
            Ok(Some(primary_session)) => match self
                .validate_restored_session(primary_session, cancellation.clone())
                .await
            {
                Ok((session, validated)) => (session, validated),
                Err(primary_error) => {
                    let Some(legacy) = legacy_session else {
                        return self.fail_restore(generation, primary_error).await;
                    };
                    match self
                        .validate_restored_session(legacy, cancellation.clone())
                        .await
                    {
                        Ok((session, validated)) => (session, validated),
                        Err(legacy_error) => {
                            return self
                                .fail_restore(
                                    generation,
                                    merge_restore_errors(primary_error, legacy_error),
                                )
                                .await;
                        }
                    }
                }
            },
            Ok(None) => {
                let Some(legacy) = legacy_session else {
                    if legacy_raw.is_some() {
                        return self
                            .fail_restore(generation, QQMusicError::AuthenticationExpired)
                            .await;
                    }
                    *self.active_session.write().await = None;
                    self.playback_epoch.replace(None);
                    self.publish_if_current(generation, guest_state()).await;
                    return Ok(self.snapshot().await);
                };
                match self
                    .validate_restored_session(legacy, cancellation.clone())
                    .await
                {
                    Ok((session, validated)) => (session, validated),
                    Err(error) => return self.fail_restore(generation, error).await,
                }
            }
            Err(QQMusicError::Storage) => {
                self.publish_secure_store_unavailable_if_current(generation)
                    .await;
                return Err(QQMusicError::Storage);
            }
            Err(primary_error) => {
                let Some(legacy) = legacy_session else {
                    return self.fail_restore(generation, primary_error).await;
                };
                match self
                    .validate_restored_session(legacy, cancellation.clone())
                    .await
                {
                    Ok((session, validated)) => (session, validated),
                    Err(legacy_error) => {
                        return self
                            .fail_restore(
                                generation,
                                merge_restore_errors(primary_error, legacy_error),
                            )
                            .await;
                    }
                }
            }
        };

        if session.encrypted_uin.is_none() {
            session.encrypted_uin = validated.encrypted_uin.clone();
        }
        self.ensure_generation_current(generation)?;
        let prior_v2 = match self
            .credentials
            .load(crate::qmapi::credential::CREDENTIAL_V2)
            .await
        {
            Ok(prior) => prior,
            Err(_) => {
                self.publish_secure_store_unavailable_if_current(generation)
                    .await;
                return Err(QQMusicError::Storage);
            }
        };
        let prior = CredentialRollbackSnapshot {
            legacy: legacy_raw.clone(),
            v2: prior_v2,
        };
        self.ensure_generation_current(generation)?;
        session.account_cache_scope = match crate::qmapi::credential::persist_validated_v2(
            &self.credentials,
            &session,
            self.clock.now_ms(),
        )
        .await
        {
            Ok(scope) => scope,
            Err(error) => {
                return self.rollback_restore_slots(generation, &prior, error).await;
            }
        };
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_restore_slots(generation, &prior, error).await;
        }
        let serialized = match serde_json::to_string(&session) {
            Ok(serialized) => serialized,
            Err(_) => {
                return self
                    .rollback_restore_slots(generation, &prior, QQMusicError::Protocol)
                    .await;
            }
        };
        if legacy_raw.as_deref() != Some(serialized.as_str()) {
            if self
                .credentials
                .save(ACTIVE_SESSION, &serialized)
                .await
                .is_err()
            {
                return self
                    .rollback_restore_slots(generation, &prior, QQMusicError::Storage)
                    .await;
            }
            match self.credentials.load(ACTIVE_SESSION).await {
                Ok(Some(readback)) if constant_time_equivalent(&readback, &serialized) => {}
                _ => {
                    return self
                        .rollback_restore_slots(generation, &prior, QQMusicError::Storage)
                        .await;
                }
            }
        }
        self.hit_lifecycle_boundary(LifecycleBoundary::RestoreValidated)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_restore_slots(generation, &prior, error).await;
        }
        self.hit_lifecycle_boundary(LifecycleBoundary::RestoreBeforePublish)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_restore_slots(generation, &prior, error).await;
        }
        *self.active_session.write().await = Some(session);
        let epoch = self
            .active_session
            .read()
            .await
            .as_ref()
            .map(|session| AccountEpoch {
                generation,
                scope: session.account_cache_scope.clone(),
            });
        self.playback_epoch
            .replace(epoch.as_ref().map(AccountEpoch::playback_epoch));
        if !self
            .publish_authenticated_if_current(generation, validated)
            .await
        {
            *self.active_session.write().await = None;
            self.playback_epoch.replace(None);
            return self
                .rollback_restore_slots(generation, &prior, QQMusicError::Cancelled)
                .await;
        }
        Ok(self.snapshot().await)
    }

    async fn rollback_restore_slots<T>(
        &self,
        generation: u64,
        prior: &CredentialRollbackSnapshot,
        error: QQMusicError,
    ) -> Result<T, QQMusicError> {
        if !self.restore_credential_slots(prior).await {
            self.publish_secure_store_unavailable_if_current(generation)
                .await;
            return Err(QQMusicError::Storage);
        }
        *self.active_session.write().await = None;
        self.playback_epoch.replace(None);
        match error {
            QQMusicError::Storage => {
                self.publish_secure_store_unavailable_if_current(generation)
                    .await;
            }
            QQMusicError::Cancelled => {}
            _ => {
                self.publish_if_current(generation, restore_error_state(&error))
                    .await;
            }
        }
        Err(error)
    }

    async fn validate_restored_session(
        &self,
        mut session: SessionRecord,
        cancellation: CancellationToken,
    ) -> Result<(SessionRecord, ValidatedAccount), QQMusicError> {
        let now_ms = self.clock.now_ms();
        if session.expires_at_ms <= now_ms {
            // Some QR credentials do not expose a server-authored lifetime or
            // refresh material. Their local 24-hour deadline is therefore a
            // revalidation lease, not proof that the music key is invalid.
            // Extend only in memory; the session is persisted after the
            // cancellable upstream validation below succeeds.
            session.expires_at_ms = now_ms.saturating_add(FALLBACK_SESSION_LIFETIME_MS);
            tracing::debug!(
                target: "qqmusic.auth",
                "locally expired session will be revalidated online"
            );
        }
        if session.encrypted_uin.is_none() {
            session.encrypted_uin = encrypted_uin_from_cookie_header(&session.cookie_header);
        }
        let validated = self
            .protocol
            .validate_session(&session, cancellation)
            .await?;
        Ok((session, validated))
    }

    async fn fail_restore<T>(
        &self,
        generation: u64,
        error: QQMusicError,
    ) -> Result<T, QQMusicError> {
        tracing::warn!(
            error_code = error.code(),
            "QQ Music secure session restore validation failed"
        );
        self.ensure_generation_current(generation)?;
        *self.active_session.write().await = None;
        self.playback_epoch.replace(None);
        self.publish_if_current(generation, restore_error_state(&error))
            .await;
        Err(error)
    }

    pub(crate) async fn logout(&self) -> Result<AccountSnapshot, QQMusicError> {
        let (generation, _) = self.begin_generation().await;
        {
            let mut active = self.active_attempt.lock().await;
            if active
                .as_ref()
                .is_some_and(|attempt| attempt.generation < generation)
            {
                if let Some(attempt) = active.take() {
                    attempt.cancellation.cancel();
                }
            }
        }
        self.cancel_owner_signals_before(generation);
        let _lifecycle = self.lifecycle.lock().await;
        // A cold logout has no in-memory account state, but the active record
        // still carries the opaque cache scope needed for a targeted cleanup.
        // Read it before deleting credentials; malformed/unavailable records
        // never widen cleanup to another account.
        let in_memory_scope = self
            .active_session
            .read()
            .await
            .as_ref()
            .map(|session| session.account_cache_scope.clone());
        let cache_scope = match in_memory_scope {
            Some(scope) => Some(scope),
            None => self
                .credentials
                .load(ACTIVE_SESSION)
                .await
                .ok()
                .flatten()
                .and_then(|raw| serde_json::from_str::<SessionRecord>(&raw).ok())
                .map(|session| session.account_cache_scope),
        };
        let staging = self.credentials.delete(STAGING_SESSION).await;
        let active = self.credentials.delete(ACTIVE_SESSION).await;
        let v2 = self.clear_credential_v2().await;
        let account_cache = cache_scope
            .as_ref()
            .map(|scope| self.clear_account_cache_for(scope))
            .unwrap_or(Ok(()));
        *self.active_session.write().await = None;
        self.playback_epoch.replace(None);
        let credential_delete_failed = staging.is_err() || active.is_err() || v2.is_err();
        if credential_delete_failed {
            self.publish_secure_store_unavailable_if_current(generation)
                .await;
            return Err(QQMusicError::Storage);
        }
        if !self.publish_if_current(generation, guest_state()).await {
            return Err(QQMusicError::Cancelled);
        }
        if account_cache.is_err() {
            return Err(QQMusicError::Storage);
        }
        Ok(self.snapshot().await)
    }

    async fn poll_loop(self: Arc<Self>, generation: u64, attempt_id: String) {
        loop {
            let Some((challenge, cancellation, _, expires_at_ms, poll_after_ms)) =
                self.poll_context(generation, &attempt_id).await
            else {
                return;
            };
            if self.clock.now_ms() >= expires_at_ms {
                self.finish_attempt(
                    generation,
                    &attempt_id,
                    AccountState::Expired {
                        attempt_id: Some(attempt_id.clone()),
                        profile: (),
                        entitlement: (),
                    },
                )
                .await;
                return;
            }
            let poll = self
                .protocol
                .poll_challenge(&challenge, cancellation.clone());
            tokio::pin!(poll);
            let result = loop {
                let Some((_, _, owner_deadline, _, _)) =
                    self.poll_context(generation, &attempt_id).await
                else {
                    return;
                };
                tokio::select! {
                    biased;
                    _ = cancellation.cancelled() => return,
                    _ = tokio::time::sleep_until(owner_deadline) => {
                        if self.expire_owner_if_due(generation, &attempt_id).await {
                            return;
                        }
                    }
                    result = &mut poll => break result,
                }
            };
            if !self.is_current(generation) || cancellation.is_cancelled() {
                return;
            }
            match result {
                Ok(AuthPollResult::WaitingForScan) => {
                    self.publish_waiting(generation, &attempt_id, false).await;
                }
                Ok(AuthPollResult::WaitingForConfirmation) => {
                    self.publish_waiting(generation, &attempt_id, true).await;
                }
                Ok(AuthPollResult::Expired) => {
                    self.finish_attempt(
                        generation,
                        &attempt_id,
                        AccountState::Expired {
                            attempt_id: Some(attempt_id.clone()),
                            profile: (),
                            entitlement: (),
                        },
                    )
                    .await;
                    return;
                }
                Ok(AuthPollResult::Rejected) => {
                    self.finish_attempt(
                        generation,
                        &attempt_id,
                        AccountState::Rejected {
                            attempt_id: Some(attempt_id.clone()),
                            profile: (),
                            entitlement: (),
                        },
                    )
                    .await;
                    return;
                }
                Ok(AuthPollResult::Confirmed(session)) => {
                    if !self.take_attempt(generation, &attempt_id, false).await {
                        return;
                    }
                    let promotion = self
                        .promote_session_observed(
                            generation,
                            cancellation.clone(),
                            session,
                            challenge
                                .mobile_worker
                                .as_ref()
                                .map(|worker| worker.tag.as_str()),
                        )
                        .await;
                    self.clear_owner_signal(&attempt_id);
                    if let Err(error) = promotion {
                        if self.is_current(generation)
                            && self.snapshot().await.state_name() != "secure-store-unavailable"
                        {
                            self.publish_if_current(generation, error_state(&attempt_id, &error))
                                .await;
                        }
                    }
                    return;
                }
                Err(error) => {
                    // MQTT uses a unicast authorization event. Reconnecting with a fresh
                    // client cannot prove missed credentials will be replayed. Preserve the
                    // network outcome and require an explicit new attempt instead.
                    self.finish_attempt_with_error(generation, &attempt_id, &error)
                        .await;
                    return;
                }
            }

            let Some((_, cancellation, owner_deadline, _, _)) =
                self.poll_context(generation, &attempt_id).await
            else {
                return;
            };
            tokio::select! {
                biased;
                _ = cancellation.cancelled() => return,
                _ = tokio::time::sleep_until(owner_deadline) => {
                    if self.expire_owner_if_due(generation, &attempt_id).await {
                        return;
                    }
                }
                _ = tokio::time::sleep(Duration::from_millis(poll_after_ms)) => {}
            }
        }
    }

    async fn oauth_owner_loop(self: Arc<Self>, generation: u64, attempt_id: String) {
        loop {
            let Some((cancellation, owner_deadline, attempt_deadline)) =
                self.oauth_context(generation, &attempt_id).await
            else {
                return;
            };
            let deadline = owner_deadline.min(attempt_deadline);
            tokio::select! {
                _ = cancellation.cancelled() => return,
                _ = tokio::time::sleep_until(deadline) => {}
            }
            if Instant::now() >= attempt_deadline {
                self.finish_attempt(
                    generation,
                    &attempt_id,
                    AccountState::Expired {
                        attempt_id: Some(attempt_id.clone()),
                        profile: (),
                        entitlement: (),
                    },
                )
                .await;
                return;
            }
            if self.expire_owner_if_due(generation, &attempt_id).await {
                return;
            }
        }
    }

    async fn promote_session(
        &self,
        generation: u64,
        cancellation: CancellationToken,
        candidate: SessionRecord,
    ) -> Result<AccountSnapshot, QQMusicError> {
        self.promote_session_observed(generation, cancellation, candidate, None)
            .await
    }

    async fn promote_session_observed(
        &self,
        generation: u64,
        cancellation: CancellationToken,
        mut candidate: SessionRecord,
        diagnostic_tag: Option<&str>,
    ) -> Result<AccountSnapshot, QQMusicError> {
        let started = Instant::now();
        tracing::info!(target: "qqmusic.auth", attempt_tag = diagnostic_tag, generation,
            stage = "identity-validation-started", credential_committed = false,
            "login credential promotion");
        let candidate_validation = self
            .protocol
            .validate_session(&candidate, cancellation.clone())
            .await
            .inspect_err(|error| {
                tracing::warn!(target: "qqmusic.auth", attempt_tag = diagnostic_tag, generation,
                    stage = "identity-validation-failed", error_code = error.code(),
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    credential_committed = false, "login credential promotion");
            })?;
        tracing::info!(target: "qqmusic.auth", attempt_tag = diagnostic_tag, generation,
            stage = "identity-validated", credential_committed = false,
            "login credential promotion");
        if candidate.encrypted_uin.is_none() {
            candidate.encrypted_uin = encrypted_uin_from_cookie_header(&candidate.cookie_header)
                .or(candidate_validation.encrypted_uin);
        }
        self.hit_lifecycle_boundary(LifecycleBoundary::CandidateValidated)
            .await;
        self.ensure_generation_current(generation)?;
        let _lifecycle = self.lifecycle.lock().await;
        self.ensure_generation_current(generation)?;

        let prior_legacy = match self.credentials.load(ACTIVE_SESSION).await {
            Ok(prior) => prior,
            Err(_) => {
                self.publish_secure_store_unavailable_if_current(generation)
                    .await;
                return Err(QQMusicError::Storage);
            }
        };
        let prior_v2 = match self
            .credentials
            .load(crate::qmapi::credential::CREDENTIAL_V2)
            .await
        {
            Ok(prior) => prior,
            Err(_) => {
                self.publish_secure_store_unavailable_if_current(generation)
                    .await;
                return Err(QQMusicError::Storage);
            }
        };
        let prior = CredentialRollbackSnapshot {
            legacy: prior_legacy,
            v2: prior_v2,
        };
        self.ensure_generation_current(generation)?;
        let serialized = serde_json::to_string(&candidate).map_err(|_| QQMusicError::Protocol)?;

        self.hit_lifecycle_boundary(LifecycleBoundary::BeforeStagingSave)
            .await;
        self.ensure_generation_current(generation)?;
        tracing::info!(target: "qqmusic.auth", attempt_tag = diagnostic_tag, generation,
            stage = "secure-storage-started", credential_committed = false,
            "login credential promotion");

        if self
            .credentials
            .save(STAGING_SESSION, &serialized)
            .await
            .is_err()
        {
            return self
                .fail_before_active(generation, QQMusicError::Storage)
                .await;
        }
        self.hit_lifecycle_boundary(LifecycleBoundary::AfterStagingSave)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.fail_before_active(generation, error).await;
        }
        let staged_raw = match self.credentials.load(STAGING_SESSION).await {
            Ok(Some(raw)) if constant_time_equivalent(&raw, &serialized) => raw,
            _ => {
                return self
                    .fail_before_active(generation, QQMusicError::Storage)
                    .await;
            }
        };
        self.hit_lifecycle_boundary(LifecycleBoundary::AfterStagingReadback)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.fail_before_active(generation, error).await;
        }
        let staged: SessionRecord = match serde_json::from_str(&staged_raw) {
            Ok(staged) => staged,
            Err(_) => {
                return self
                    .fail_before_active(generation, QQMusicError::Storage)
                    .await;
            }
        };
        let validated = match self.protocol.validate_session(&staged, cancellation).await {
            Ok(validated) => validated,
            Err(error) => return self.fail_before_active(generation, error).await,
        };
        self.hit_lifecycle_boundary(LifecycleBoundary::AfterStagedValidation)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.fail_before_active(generation, error).await;
        }

        self.hit_lifecycle_boundary(LifecycleBoundary::BeforeActiveSave)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.fail_before_active(generation, error).await;
        }

        if self
            .credentials
            .save(ACTIVE_SESSION, &serialized)
            .await
            .is_err()
        {
            return self
                .rollback_after_active(generation, &prior, QQMusicError::Storage)
                .await;
        }
        self.hit_lifecycle_boundary(LifecycleBoundary::AfterActiveSave)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_after_active(generation, &prior, error).await;
        }
        match self.credentials.load(ACTIVE_SESSION).await {
            Ok(Some(active)) if constant_time_equivalent(&active, &serialized) => {}
            _ => {
                return self
                    .rollback_after_active(generation, &prior, QQMusicError::Storage)
                    .await;
            }
        }
        self.hit_lifecycle_boundary(LifecycleBoundary::AfterActiveReadback)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_after_active(generation, &prior, error).await;
        }
        if let Err(error) = self.persist_credential_v2(&candidate).await {
            return self.rollback_after_active(generation, &prior, error).await;
        }
        if self.credentials.delete(STAGING_SESSION).await.is_err() {
            return self
                .rollback_after_active(generation, &prior, QQMusicError::Storage)
                .await;
        }
        self.hit_lifecycle_boundary(LifecycleBoundary::AfterStagingDelete)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_after_active(generation, &prior, error).await;
        }
        if self
            .clear_account_cache_for(&candidate.account_cache_scope)
            .is_err()
        {
            return self
                .rollback_after_active(generation, &prior, QQMusicError::Storage)
                .await;
        }
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_after_active(generation, &prior, error).await;
        }

        self.hit_lifecycle_boundary(LifecycleBoundary::BeforePublish)
            .await;
        if let Err(error) = self.ensure_generation_current(generation) {
            return self.rollback_after_active(generation, &prior, error).await;
        }

        *self.active_session.write().await = Some(candidate);
        let epoch = self
            .active_session
            .read()
            .await
            .as_ref()
            .map(|session| AccountEpoch {
                generation,
                scope: session.account_cache_scope.clone(),
            });
        self.playback_epoch
            .replace(epoch.as_ref().map(AccountEpoch::playback_epoch));
        if !self
            .publish_authenticated_if_current(generation, validated)
            .await
        {
            *self.active_session.write().await = None;
            self.playback_epoch.replace(None);
            return self
                .rollback_after_active(generation, &prior, QQMusicError::Cancelled)
                .await;
        }
        tracing::info!(target: "qqmusic.auth", attempt_tag = diagnostic_tag, generation,
            stage = "credential-committed", credential_committed = true,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "login credential promotion completed");
        Ok(self.snapshot().await)
    }

    async fn fail_before_active<T>(
        &self,
        generation: u64,
        error: QQMusicError,
    ) -> Result<T, QQMusicError> {
        if self.credentials.delete(STAGING_SESSION).await.is_err() {
            self.publish_secure_store_unavailable_if_current(generation)
                .await;
            return Err(QQMusicError::Storage);
        }
        Err(error)
    }

    async fn rollback_after_active<T>(
        &self,
        generation: u64,
        prior: &CredentialRollbackSnapshot,
        error: QQMusicError,
    ) -> Result<T, QQMusicError> {
        let restore = if let Some(prior) = prior.legacy.as_deref() {
            self.credentials.save(ACTIVE_SESSION, prior).await
        } else {
            self.credentials.delete(ACTIVE_SESSION).await
        };
        let v2_restored = self.restore_credential_v2_raw(prior.v2.as_deref()).await;
        let active = self.credentials.load(ACTIVE_SESSION).await;
        let restored = match (prior.legacy.as_deref(), active) {
            (Some(expected), Ok(Some(actual))) => constant_time_equivalent(expected, &actual),
            (None, Ok(None)) => true,
            _ => false,
        };
        let staging = self.credentials.delete(STAGING_SESSION).await;
        let rollback_failed = restore.is_err() || !restored || !v2_restored || staging.is_err();
        if rollback_failed {
            self.publish_secure_store_unavailable_if_current(generation)
                .await;
            return Err(QQMusicError::Storage);
        }
        Err(error)
    }

    async fn poll_context(
        &self,
        generation: u64,
        attempt_id: &str,
    ) -> Option<(AuthChallenge, CancellationToken, Instant, u64, u64)> {
        let active = self.active_attempt.lock().await;
        let current = active.as_ref().filter(|current| {
            current.generation == generation
                && current.attempt_id == attempt_id
                && self.is_current(generation)
        })?;
        Some((
            current.challenge.as_ref()?.poll_copy(),
            current.cancellation.clone(),
            current.owner_deadline,
            current.expires_at_ms,
            current.poll_after_ms,
        ))
    }

    async fn oauth_context(
        &self,
        generation: u64,
        attempt_id: &str,
    ) -> Option<(CancellationToken, Instant, Instant)> {
        let active = self.active_attempt.lock().await;
        let current = active.as_ref().filter(|current| {
            current.generation == generation
                && current.attempt_id == attempt_id
                && self.is_current(generation)
        })?;
        let oauth = current.oauth.as_ref()?;
        Some((
            current.cancellation.clone(),
            current.owner_deadline,
            oauth.deadline,
        ))
    }

    async fn publish_waiting(&self, generation: u64, attempt_id: &str, scanned: bool) {
        let mut active = self.active_attempt.lock().await;
        let Some(current) = active.as_mut().filter(|current| {
            current.generation == generation
                && current.attempt_id == attempt_id
                && self.is_current(generation)
        }) else {
            return;
        };
        let state = if scanned {
            if let Some(challenge) = current.challenge.as_mut() {
                challenge.qr_bytes.clear();
                challenge.qr_bytes.shrink_to_fit();
            }
            AccountState::WaitingForConfirmation {
                attempt_id: current.attempt_id.clone(),
                owner_lease_id: current.owner_lease_id.clone(),
                expires_at_ms: current.expires_at_ms,
                poll_after_ms: current.poll_after_ms,
                profile: (),
                entitlement: (),
            }
        } else {
            let Some(challenge) = current.challenge.as_ref() else {
                return;
            };
            if challenge.qr_bytes.is_empty() {
                return;
            }
            AccountState::WaitingForScan {
                attempt_id: current.attempt_id.clone(),
                owner_lease_id: current.owner_lease_id.clone(),
                qr_image_data_uri: format!(
                    "data:{};base64,{}",
                    challenge.mime_type,
                    BASE64.encode(&challenge.qr_bytes)
                ),
                expires_at_ms: current.expires_at_ms,
                poll_after_ms: current.poll_after_ms,
                launch_url: challenge.mobile_launch_url.clone(),
                profile: (),
                entitlement: (),
            }
        };
        drop(active);
        self.publish_if_current(generation, state).await;
    }

    async fn expire_owner_if_due(self: &Arc<Self>, generation: u64, attempt_id: &str) -> bool {
        let active = self.active_attempt.lock().await;
        let Some(current) = active
            .as_ref()
            .filter(|current| current.generation == generation && current.attempt_id == attempt_id)
        else {
            return true;
        };
        if Instant::now() < current.owner_deadline {
            return false;
        }
        drop(active);
        let Some((owner, cleanup_generation)) = self.release_login_owner() else {
            return !self.is_current(generation);
        };
        tracing::info!(target: "qqmusic.auth", reason = "owner-lease-expired", "login owner was released");
        self.cleanup_owner_loss(cleanup_generation, owner.attempt_id)
            .await;
        true
    }

    async fn take_attempt(&self, generation: u64, attempt_id: &str, cancel: bool) -> bool {
        let mut active = self.active_attempt.lock().await;
        let matches = active.as_ref().is_some_and(|current| {
            current.generation == generation && current.attempt_id == attempt_id
        });
        if !matches {
            return false;
        }
        let removed = active.take();
        if let Some(current) = removed.as_ref().filter(|_| cancel) {
            current.cancellation.cancel();
        }
        drop(active);
        if cancel {
            self.clear_owner_signal(attempt_id);
        }
        true
    }

    async fn finish_attempt(&self, generation: u64, attempt_id: &str, state: AccountState) {
        if self.take_attempt(generation, attempt_id, true).await {
            self.publish_if_current(generation, state).await;
        }
    }

    async fn finish_attempt_with_error(
        &self,
        generation: u64,
        attempt_id: &str,
        error: &QQMusicError,
    ) {
        self.finish_attempt(generation, attempt_id, error_state(attempt_id, error))
            .await;
    }

    async fn begin_generation(&self) -> (u64, CancellationToken) {
        let _state_order = self.snapshot.write().await;
        self.advance_generation()
    }

    fn advance_generation(&self) -> (u64, CancellationToken) {
        let mut token = self
            .generation_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        token.cancel();
        self.playback_epoch.replace(None);
        *token = CancellationToken::new();
        (generation, token.clone())
    }

    fn install_owner_signal(&self, signal: OwnerSignal) {
        let mut current = self
            .owner_signal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(previous) = current.replace(signal) {
            previous.cancellation.cancel();
        }
    }

    fn clear_owner_signal(&self, attempt_id: &str) {
        let mut current = self
            .owner_signal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current
            .as_ref()
            .is_some_and(|owner| owner.attempt_id == attempt_id)
        {
            current.take();
        }
    }

    fn cancel_owner_signals_before(&self, generation: u64) {
        let mut current = self
            .owner_signal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current
            .as_ref()
            .is_some_and(|owner| owner.generation < generation)
        {
            if let Some(owner) = current.take() {
                owner.cancellation.cancel();
            }
        }
    }

    fn release_owner_signal_for_generation(&self, generation: u64) {
        let mut current = self
            .owner_signal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current
            .as_ref()
            .is_some_and(|owner| owner.generation == generation)
        {
            current.take();
        }
    }

    async fn cleanup_owner_loss(&self, generation: u64, attempt_id: String) {
        let _lifecycle = self.lifecycle.lock().await;
        let mut active = self.active_attempt.lock().await;
        if active.as_ref().is_some_and(|attempt| {
            attempt.attempt_id == attempt_id && attempt.generation < generation
        }) {
            if let Some(attempt) = active.take() {
                attempt.cancellation.cancel();
            }
        }
        drop(active);
        self.publish_if_current(
            generation,
            AccountState::Cancelled {
                attempt_id: Some(attempt_id),
                profile: (),
                entitlement: (),
            },
        )
        .await;
    }

    fn capture_generation(&self) -> (u64, CancellationToken) {
        let token = self
            .generation_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (self.generation.load(Ordering::Acquire), token.clone())
    }

    fn is_current(&self, generation: u64) -> bool {
        self.generation.load(Ordering::Acquire) == generation
    }

    fn ensure_generation_current(&self, generation: u64) -> Result<(), QQMusicError> {
        if self.is_current(generation) {
            Ok(())
        } else {
            Err(QQMusicError::Cancelled)
        }
    }

    async fn publish_if_current(&self, generation: u64, account: AccountState) -> bool {
        let mut snapshot = self.snapshot.write().await;
        let _generation_commit = self
            .generation_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !self.is_current(generation) {
            return false;
        }
        Self::write_account(&mut snapshot, account);
        true
    }

    fn write_account(snapshot: &mut AccountSnapshot, account: AccountState) {
        let previous_state = snapshot.state_name();
        snapshot.revision = snapshot.revision.saturating_add(1);
        snapshot.capabilities = capabilities_for(&account);
        snapshot.account = account;
        tracing::info!(target: "qqmusic.auth", stage = "account-state-published",
            previous_state, next_state = snapshot.state_name(), revision = snapshot.revision,
            credential_committed = snapshot.state_name() == "authenticated",
            "account state transition");
    }

    async fn publish_authenticated_if_current(
        &self,
        generation: u64,
        validated: ValidatedAccount,
    ) -> bool {
        let mut snapshot = self.snapshot.write().await;
        let _generation_commit = self
            .generation_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !self.is_current(generation) {
            return false;
        }
        self.release_owner_signal_for_generation(generation);
        Self::write_account(
            &mut snapshot,
            AccountState::Authenticated {
                profile: validated.profile,
                entitlement: validated.entitlement,
            },
        );
        true
    }

    async fn publish_secure_store_unavailable_if_current(&self, generation: u64) -> bool {
        let mut snapshot = self.snapshot.write().await;
        let _generation_commit = self
            .generation_token
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !self.is_current(generation) {
            return false;
        }
        let (profile, entitlement) = match &snapshot.account {
            AccountState::Authenticated {
                profile,
                entitlement,
            }
            | AccountState::SessionExpired {
                profile: Some(profile),
                entitlement: Some(entitlement),
            }
            | AccountState::ReauthenticationRequired {
                profile: Some(profile),
                entitlement: Some(entitlement),
            }
            | AccountState::SecureStoreUnavailable {
                profile: Some(profile),
                entitlement: Some(entitlement),
            } => (Some(profile.clone()), Some(entitlement.clone())),
            _ => (None, None),
        };
        Self::write_account(
            &mut snapshot,
            AccountState::SecureStoreUnavailable {
                profile,
                entitlement,
            },
        );
        true
    }

    async fn hit_lifecycle_boundary(&self, boundary: LifecycleBoundary) {
        #[cfg(test)]
        {
            let barrier = self
                .lifecycle_barrier
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .as_ref()
                .filter(|barrier| barrier.boundary == boundary)
                .cloned();
            if let Some(barrier) = barrier {
                barrier.entered.notify_one();
                barrier.release.notified().await;
            }
        }
        #[cfg(not(test))]
        let _ = boundary;
    }

    #[cfg(test)]
    fn set_lifecycle_barrier(&self, boundary: LifecycleBoundary) -> Arc<LifecycleBarrier> {
        let barrier = Arc::new(LifecycleBarrier {
            boundary,
            entered: Notify::new(),
            release: Notify::new(),
        });
        *self
            .lifecycle_barrier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::clone(&barrier));
        barrier
    }

    #[cfg(test)]
    async fn challenge_bytes_for_test(&self) -> Option<Vec<u8>> {
        self.active_attempt
            .lock()
            .await
            .as_ref()
            .and_then(|attempt| attempt.challenge.as_ref())
            .map(|challenge| challenge.qr_bytes.clone())
    }

    #[cfg(test)]
    async fn poll_task_is_cancelled(&self) -> bool {
        self.active_attempt
            .lock()
            .await
            .as_ref()
            .is_none_or(|attempt| attempt.cancellation.is_cancelled())
    }
}

fn normalize_phone_number(phone: &str) -> Result<String, QQMusicError> {
    let mut digits = String::with_capacity(phone.len());
    for character in phone.chars() {
        if character.is_whitespace() || character == '-' {
            continue;
        }
        if !character.is_ascii_digit() {
            return Err(QQMusicError::InvalidRequest);
        }
        digits.push(character);
    }
    if !(5..=20).contains(&digits.len()) {
        return Err(QQMusicError::InvalidRequest);
    }
    Ok(digits)
}

fn validate_country_code(country_code: u32) -> Result<(), QQMusicError> {
    if (1..=999).contains(&country_code) {
        Ok(())
    } else {
        Err(QQMusicError::InvalidRequest)
    }
}

fn normalize_phone_auth_code(auth_code: &str) -> Result<String, QQMusicError> {
    let code = auth_code.trim();
    if !(4..=8).contains(&code.len()) || !code.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(QQMusicError::InvalidRequest);
    }
    Ok(code.to_owned())
}

fn validate_phone_security_url(raw: &str) -> Result<String, QQMusicError> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 2_048 {
        return Err(QQMusicError::MalformedResponse);
    }
    let url = Url::parse(raw).map_err(|_| QQMusicError::MalformedResponse)?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(QQMusicError::MalformedResponse);
    }
    Ok(raw.to_owned())
}

fn should_retry_phone_attempt(error: &QQMusicError) -> bool {
    matches!(
        error,
        QQMusicError::VerificationCodeInvalid
            | QQMusicError::Offline
            | QQMusicError::Timeout
            | QQMusicError::RateLimited
    )
}

fn validate_challenge(challenge: &AuthChallenge) -> Result<(), QQMusicError> {
    if challenge.qr_bytes.is_empty()
        || challenge.qr_bytes.len() > MAX_QR_BYTES
        || normalize_image_mime(&challenge.mime_type).is_none()
        || challenge.poll_secret.is_empty()
    {
        Err(QQMusicError::MalformedResponse)
    } else {
        Ok(())
    }
}

fn guest_state() -> AccountState {
    AccountState::Guest {
        profile: (),
        entitlement: (),
    }
}

fn guest_capabilities() -> AccountCapabilities {
    AccountCapabilities {
        qr_login: true,
        favorite_read: false,
        favorite_write: false,
        playlist_read: false,
        playlist_write: false,
        recent_history_read: false,
    }
}

fn capabilities_for(state: &AccountState) -> AccountCapabilities {
    if matches!(state, AccountState::Authenticated { .. }) {
        AccountCapabilities {
            qr_login: true,
            favorite_read: true,
            favorite_write: true,
            playlist_read: true,
            playlist_write: true,
            recent_history_read: true,
        }
    } else {
        guest_capabilities()
    }
}

fn error_state(attempt_id: &str, error: &QQMusicError) -> AccountState {
    let attempt_id = Some(attempt_id.to_owned());
    match error {
        QQMusicError::Cancelled => AccountState::Cancelled {
            attempt_id,
            profile: (),
            entitlement: (),
        },
        QQMusicError::Offline | QQMusicError::Timeout | QQMusicError::RateLimited => {
            AccountState::NetworkError {
                attempt_id,
                profile: (),
                entitlement: (),
            }
        }
        QQMusicError::AuthorizationRejected | QQMusicError::DeviceLimit => AccountState::Rejected {
            attempt_id,
            profile: (),
            entitlement: (),
        },
        _ => AccountState::ProtocolError {
            attempt_id,
            profile: (),
            entitlement: (),
        },
    }
}

fn restore_error_state(error: &QQMusicError) -> AccountState {
    match error {
        QQMusicError::Offline | QQMusicError::Timeout | QQMusicError::RateLimited => {
            AccountState::NetworkError {
                attempt_id: None,
                profile: (),
                entitlement: (),
            }
        }
        QQMusicError::AuthenticationExpired | QQMusicError::AuthorizationRejected => {
            AccountState::ReauthenticationRequired {
                profile: None,
                entitlement: None,
            }
        }
        _ => AccountState::ProtocolError {
            attempt_id: None,
            profile: (),
            entitlement: (),
        },
    }
}

pub(super) fn constant_time_equivalent(left: &str, right: &str) -> bool {
    left.len() == right.len() && bool::from(left.as_bytes().ct_eq(right.as_bytes()))
}

fn random_opaque_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

fn mask_identity(value: &str) -> String {
    let characters = value.chars().collect::<Vec<_>>();
    if characters.len() <= 4 {
        return "*".repeat(characters.len().max(4));
    }
    format!(
        "{}{}{}",
        characters[..2].iter().collect::<String>(),
        "*".repeat(characters.len() - 4),
        characters[characters.len() - 2..]
            .iter()
            .collect::<String>()
    )
}

fn normalize_image_mime(value: &str) -> Option<&'static str> {
    match value
        .split(';')
        .next()?
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "image/png" => Some("image/png"),
        "image/jpeg" => Some("image/jpeg"),
        _ => None,
    }
}

fn is_sanitized_avatar_url(value: &str) -> bool {
    qqmusic_api::artwork::is_sanitized_avatar_url(value)
}

#[cfg(test)]
fn normalize_avatar_url(value: &str) -> Option<String> {
    qqmusic_api::artwork::normalize_avatar_url(value)
}
#[cfg(test)]
fn fallback_qq_avatar_url(uin: &str) -> Option<String> {
    qqmusic_api::artwork::fallback_qq_avatar_url(uin)
}

#[cfg(test)]
fn require_success(response: &TransportResponse) -> Result<(), QQMusicError> {
    if response.status.is_success() {
        Ok(())
    } else {
        Err(QQMusicError::Protocol)
    }
}

fn referer_headers(referer: &str) -> Result<HeaderMap, QQMusicError> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::REFERER,
        HeaderValue::from_str(referer).map_err(|_| QQMusicError::Protocol)?,
    );
    Ok(headers)
}

fn encrypted_uin_from_cookie_header(header: &str) -> Option<String> {
    header.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (["euin", "encryptUin"].contains(&name) && !value.trim().is_empty())
            .then(|| value.trim().to_owned())
    })
}

fn numeric_u64(value: &Value, paths: &[&str]) -> Option<u64> {
    paths.iter().find_map(|path| {
        let value = value.pointer(path)?;
        value
            .as_u64()
            .or_else(|| value.as_str()?.parse::<u64>().ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qqmusic::{cache::AccountCache, clock::ManualClock, transport::TransportResponse};
    use std::{
        collections::{BTreeMap, VecDeque},
        sync::{
            atomic::{AtomicBool, AtomicUsize},
            Mutex as StdMutex,
        },
    };
    use tokio::sync::Notify;
    use yaqmc_core::{
        credentials::{CredentialError, CredentialStore},
        storage::StorageService,
    };
    use yaqmc_provider_api::{PlaybackEpochGuard, PlaybackSourceError};

    fn session(label: &str) -> SessionRecord {
        let scope_seed = label.bytes().fold(0_u128, |value, byte| {
            value.wrapping_mul(257).wrapping_add(byte as u128)
        });
        SessionRecord {
            version: SESSION_VERSION,
            uin: "1000000001".to_owned(),
            encrypted_uin: None,
            cookie_header: format!(
                "synthetic_session={label}; qm_keyst=SYNTHETIC_{label}; qqmusic_key=SYNTHETIC_{label}; tmeLoginType=2"
            ),
            expires_at_ms: 1_800_000_000_000,
            account_cache_scope: OpaqueAccountScope::parse(format!("{scope_seed:032x}"))
                .expect("valid synthetic scope"),
            login_credential: None,
        }
    }

    fn validated_account() -> ValidatedAccount {
        ValidatedAccount {
            profile: AccountProfile {
                avatar_url: Some("https://qpic.y.qq.com/synthetic-avatar.png".to_owned()),
                nickname: "Synthetic Listener".to_owned(),
                masked_identity: "10******01".to_owned(),
            },
            entitlement: AccountEntitlement {
                tier: EntitlementTier::Unknown,
                membership: MembershipState::Unknown,
                expires_at_ms: None,
                secondary_entitlements: Vec::new(),
                permitted_qualities: vec![AudioQuality::Standard],
                observed_maximum_quality: None,
                restrictions: Vec::new(),
            },
            encrypted_uin: None,
        }
    }

    #[test]
    fn avatar_url_sanitizer_allows_only_exact_tencent_https_hosts() {
        for trusted in [
            "https://qpic.y.qq.com/synthetic-avatar.png",
            "https://q.qlogo.cn/synthetic-avatar.png",
            "https://thirdwx.qlogo.cn/synthetic-avatar.png",
            "https://thirdqq.qlogo.cn/synthetic-avatar.png",
        ] {
            assert!(
                is_sanitized_avatar_url(trusted),
                "expected trusted: {trusted}"
            );
        }

        for untrusted in [
            "http://thirdwx.qlogo.cn/synthetic-avatar.png",
            "https://thirdwx.qlogo.cn:444/synthetic-avatar.png",
            "https://user:pass@thirdwx.qlogo.cn/synthetic-avatar.png",
            "https://thirdwx.qlogo.cn.evil.example/synthetic-avatar.png",
            "https://qlogo.cn/synthetic-avatar.png",
        ] {
            assert!(
                !is_sanitized_avatar_url(untrusted),
                "expected untrusted: {untrusted}"
            );
        }
    }

    #[test]
    fn avatar_url_normalizer_upgrades_only_exact_tencent_hosts() {
        for (input, expected) in [
            (
                "//q.qlogo.cn/headimg_dl?dst_uin=1000000001&spec=640",
                "https://q.qlogo.cn/headimg_dl?dst_uin=1000000001&spec=640",
            ),
            (
                "http://thirdwx.qlogo.cn/mmopen/synthetic",
                "https://thirdwx.qlogo.cn/mmopen/synthetic",
            ),
            (
                "https://qpic.y.qq.com/synthetic-avatar.png",
                "https://qpic.y.qq.com/synthetic-avatar.png",
            ),
        ] {
            assert_eq!(normalize_avatar_url(input).as_deref(), Some(expected));
        }

        for rejected in [
            "http://thirdwx.qlogo.cn.evil.example/avatar.png",
            "//evil.example/avatar.png",
            "javascript:alert(1)",
        ] {
            assert_eq!(normalize_avatar_url(rejected), None, "rejected: {rejected}");
        }
    }

    #[test]
    fn qq_avatar_fallback_accepts_only_plausible_numeric_qq_ids() {
        assert_eq!(
            fallback_qq_avatar_url("1000000001").as_deref(),
            Some("https://q.qlogo.cn/headimg_dl?dst_uin=1000000001&spec=640")
        );
        for rejected in ["", "1234", "1000000000000", "wx-user", "10000?x=1"] {
            assert_eq!(
                fallback_qq_avatar_url(rejected),
                None,
                "rejected: {rejected}"
            );
        }
    }

    struct FakeProtocol {
        results: Mutex<VecDeque<AuthPollResult>>,
        poll_count: AtomicUsize,
        validation_count: AtomicUsize,
        poll_entered: Notify,
        poll_release: Notify,
        hold_poll: AtomicBool,
        blocked_validation_call: AtomicUsize,
        validation_entered: Notify,
        validation_release: Notify,
        invalid_challenge: AtomicBool,
        poll_errors: StdMutex<VecDeque<QQMusicError>>,
        validation_errors: StdMutex<VecDeque<QQMusicError>>,
        oauth_exchange: StdMutex<Option<(OAuthLoginProvider, String)>>,
        phone_send_calls: StdMutex<Vec<(String, u32)>>,
        phone_code_outcomes: StdMutex<VecDeque<Result<PhoneAuthCodeOutcome, QQMusicError>>>,
        phone_authorize_calls: StdMutex<Vec<(String, String)>>,
        phone_authorize_results: StdMutex<VecDeque<Result<SessionRecord, QQMusicError>>>,
        refresh_count: AtomicUsize,
        refresh_result: StdMutex<Option<Result<qqmusic_api::Credential, QQMusicError>>>,
    }

    impl FakeProtocol {
        fn new(results: Vec<AuthPollResult>) -> Self {
            Self {
                results: Mutex::new(results.into()),
                poll_count: AtomicUsize::new(0),
                validation_count: AtomicUsize::new(0),
                poll_entered: Notify::new(),
                poll_release: Notify::new(),
                hold_poll: AtomicBool::new(false),
                blocked_validation_call: AtomicUsize::new(0),
                validation_entered: Notify::new(),
                validation_release: Notify::new(),
                invalid_challenge: AtomicBool::new(false),
                poll_errors: StdMutex::new(VecDeque::new()),
                validation_errors: StdMutex::new(VecDeque::new()),
                oauth_exchange: StdMutex::new(None),
                phone_send_calls: StdMutex::new(Vec::new()),
                phone_code_outcomes: StdMutex::new(VecDeque::new()),
                phone_authorize_calls: StdMutex::new(Vec::new()),
                phone_authorize_results: StdMutex::new(VecDeque::new()),
                refresh_count: AtomicUsize::new(0),
                refresh_result: StdMutex::new(None),
            }
        }

        fn hold_poll(&self) {
            self.hold_poll.store(true, Ordering::Release);
        }

        fn block_validation(&self, call: usize) {
            self.blocked_validation_call.store(call, Ordering::Release);
        }

        fn return_invalid_challenge(&self) {
            self.invalid_challenge.store(true, Ordering::Release);
        }

        fn fail_poll(&self, error: QQMusicError) {
            self.poll_errors
                .lock()
                .expect("poll error lock")
                .push_back(error);
        }

        fn fail_validation(&self, error: QQMusicError) {
            self.validation_errors
                .lock()
                .expect("validation error lock")
                .push_back(error);
        }

        fn fail_validations(&self, errors: impl IntoIterator<Item = QQMusicError>) {
            self.validation_errors
                .lock()
                .expect("validation error lock")
                .extend(errors);
        }

        fn push_phone_code_outcome(&self, outcome: Result<PhoneAuthCodeOutcome, QQMusicError>) {
            self.phone_code_outcomes
                .lock()
                .expect("phone code outcome lock")
                .push_back(outcome);
        }

        fn push_phone_authorize_result(&self, result: Result<SessionRecord, QQMusicError>) {
            self.phone_authorize_results
                .lock()
                .expect("phone authorize result lock")
                .push_back(result);
        }
    }

    #[async_trait]
    impl QQMusicAuthProtocol for FakeProtocol {
        async fn create_challenge(
            &self,
            _cancellation: CancellationToken,
        ) -> Result<AuthChallenge, QQMusicError> {
            Ok(AuthChallenge {
                qr_bytes: if self.invalid_challenge.load(Ordering::Acquire) {
                    Vec::new()
                } else {
                    b"synthetic-image".to_vec()
                },
                mime_type: "image/png".to_owned(),
                poll_secret: "synthetic-poll-secret".to_owned(),
                expires_at_ms: 1_800_000_000_000,
                mobile_launch_url: None,
                mobile_worker: None,
            })
        }

        async fn create_mobile_challenge(
            &self,
            cancellation: CancellationToken,
        ) -> Result<AuthChallenge, QQMusicError> {
            let mut challenge = self.create_challenge(cancellation).await?;
            challenge.mobile_launch_url = Some(
                "https://y.qq.com/m/client/qr_code_login/authorize.html?qrcode_id=synthetic"
                    .to_owned(),
            );
            Ok(challenge)
        }

        async fn send_phone_login_code(
            &self,
            phone: &str,
            country_code: u32,
            _cancellation: CancellationToken,
        ) -> Result<PhoneAuthCodeOutcome, QQMusicError> {
            self.phone_send_calls
                .lock()
                .expect("phone send call lock")
                .push((phone.to_owned(), country_code));
            self.phone_code_outcomes
                .lock()
                .expect("phone code outcome lock")
                .pop_front()
                .unwrap_or(Ok(PhoneAuthCodeOutcome::Sent))
        }

        async fn complete_phone_login(
            &self,
            phone: &str,
            auth_code: &str,
            _cancellation: CancellationToken,
        ) -> Result<SessionRecord, QQMusicError> {
            self.phone_authorize_calls
                .lock()
                .expect("phone authorize call lock")
                .push((phone.to_owned(), auth_code.to_owned()));
            self.phone_authorize_results
                .lock()
                .expect("phone authorize result lock")
                .pop_front()
                .unwrap_or_else(|| Ok(session("phone")))
        }

        async fn poll_challenge(
            &self,
            _challenge: &AuthChallenge,
            _cancellation: CancellationToken,
        ) -> Result<AuthPollResult, QQMusicError> {
            self.poll_count.fetch_add(1, Ordering::AcqRel);
            if self.hold_poll.load(Ordering::Acquire) {
                self.poll_entered.notify_one();
                self.poll_release.notified().await;
            }
            if let Some(error) = self
                .poll_errors
                .lock()
                .expect("poll error lock")
                .pop_front()
            {
                return Err(error);
            }
            match self.results.lock().await.pop_front() {
                Some(result) => Ok(result),
                None => std::future::pending().await,
            }
        }

        async fn exchange_oauth_code(
            &self,
            provider: OAuthLoginProvider,
            code: &str,
            _cancellation: CancellationToken,
        ) -> Result<SessionRecord, QQMusicError> {
            *self.oauth_exchange.lock().expect("OAuth exchange lock") =
                Some((provider, code.to_owned()));
            Ok(session("oauth"))
        }

        async fn validate_session(
            &self,
            _session: &SessionRecord,
            _cancellation: CancellationToken,
        ) -> Result<ValidatedAccount, QQMusicError> {
            let call = self.validation_count.fetch_add(1, Ordering::AcqRel) + 1;
            if self.blocked_validation_call.load(Ordering::Acquire) == call {
                self.validation_entered.notify_one();
                self.validation_release.notified().await;
            }
            if let Some(error) = self
                .validation_errors
                .lock()
                .expect("validation error lock")
                .pop_front()
            {
                return Err(error);
            }
            Ok(validated_account())
        }

        async fn refresh_credential(
            &self,
            credential: qqmusic_api::Credential,
            _cancellation: CancellationToken,
        ) -> Result<qqmusic_api::Credential, QQMusicError> {
            self.refresh_count.fetch_add(1, Ordering::AcqRel);
            assert_eq!(credential.refresh_token, "SYNTHETIC_REFRESH_TOKEN");
            assert_eq!(credential.refresh_key, "SYNTHETIC_REFRESH_KEY");
            self.refresh_result
                .lock()
                .expect("refresh result lock")
                .take()
                .unwrap_or(Err(QQMusicError::AuthenticationExpired))
        }
    }

    #[derive(Clone, Copy)]
    enum CredentialFault {
        ActiveLoadOnce,
        PartialActiveSave,
        PartialV2Save,
        ActiveReadback,
        StagingSave,
        StagingDelete,
        StagingDeleteAlways,
    }

    #[derive(Default)]
    struct RecordingCredentialStore {
        values: StdMutex<BTreeMap<String, String>>,
        operations: StdMutex<Vec<String>>,
        fault: StdMutex<Option<CredentialFault>>,
        active_save_seen: AtomicBool,
    }

    impl RecordingCredentialStore {
        fn with_fault(fault: CredentialFault) -> Self {
            Self {
                fault: StdMutex::new(Some(fault)),
                ..Self::default()
            }
        }

        fn operations(&self) -> Vec<String> {
            self.operations.lock().expect("operations lock").clone()
        }

        fn value(&self, account: &str) -> Option<String> {
            self.values
                .lock()
                .expect("values lock")
                .get(account)
                .cloned()
        }

        fn seed(&self, account: &str, value: String) {
            self.values
                .lock()
                .expect("values lock")
                .insert(account.to_owned(), value);
        }

        fn consume_fault(&self, expected: CredentialFault) -> bool {
            let mut fault = self.fault.lock().expect("fault lock");
            if fault.as_ref().is_some_and(|actual| {
                std::mem::discriminant(actual) == std::mem::discriminant(&expected)
            }) {
                fault.take();
                true
            } else {
                false
            }
        }
    }

    impl CredentialStore for RecordingCredentialStore {
        fn load(&self, account: &str) -> Result<Option<String>, CredentialError> {
            self.operations
                .lock()
                .expect("operations lock")
                .push(format!("load:{account}"));
            if account == ACTIVE_SESSION && self.consume_fault(CredentialFault::ActiveLoadOnce) {
                return Err(CredentialError::OperationFailed);
            }
            if account == ACTIVE_SESSION
                && self.active_save_seen.load(Ordering::Acquire)
                && self.consume_fault(CredentialFault::ActiveReadback)
            {
                return Err(CredentialError::OperationFailed);
            }
            Ok(self.value(account))
        }

        fn save(&self, account: &str, secret: &str) -> Result<(), CredentialError> {
            self.operations
                .lock()
                .expect("operations lock")
                .push(format!("save:{account}"));
            if account == STAGING_SESSION && self.consume_fault(CredentialFault::StagingSave) {
                self.seed(account, secret.to_owned());
                return Err(CredentialError::OperationFailed);
            }
            self.seed(account, secret.to_owned());
            if account == crate::qmapi::credential::CREDENTIAL_V2
                && self.consume_fault(CredentialFault::PartialV2Save)
            {
                return Err(CredentialError::OperationFailed);
            }
            if account == ACTIVE_SESSION {
                self.active_save_seen.store(true, Ordering::Release);
                if self.consume_fault(CredentialFault::PartialActiveSave) {
                    return Err(CredentialError::OperationFailed);
                }
            }
            Ok(())
        }

        fn delete(&self, account: &str) -> Result<(), CredentialError> {
            self.operations
                .lock()
                .expect("operations lock")
                .push(format!("delete:{account}"));
            if account == STAGING_SESSION
                && ((self.active_save_seen.load(Ordering::Acquire)
                    && self.consume_fault(CredentialFault::StagingDelete))
                    || self.consume_fault(CredentialFault::StagingDeleteAlways))
            {
                return Err(CredentialError::OperationFailed);
            }
            self.values.lock().expect("values lock").remove(account);
            Ok(())
        }
    }

    fn auth_service(
        protocol: Arc<FakeProtocol>,
        credentials: Arc<RecordingCredentialStore>,
    ) -> Arc<QQMusicAuthService> {
        auth_service_with_storage(protocol, credentials).0
    }

    fn auth_service_with_storage(
        protocol: Arc<FakeProtocol>,
        credentials: Arc<RecordingCredentialStore>,
    ) -> (Arc<QQMusicAuthService>, Arc<StorageService>) {
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000_000));
        auth_service_with_clock(protocol, credentials, clock)
    }

    fn auth_service_with_clock(
        protocol: Arc<FakeProtocol>,
        credentials: Arc<RecordingCredentialStore>,
        clock: Arc<dyn Clock>,
    ) -> (Arc<QQMusicAuthService>, Arc<StorageService>) {
        let protocol: Arc<dyn QQMusicAuthProtocol> = protocol;
        let credentials: Arc<dyn CredentialStore> = credentials;
        let storage = Arc::new(StorageService::temporary());
        (
            Arc::new(QQMusicAuthService::new(
                protocol,
                SpawnBlockingCredentialStore::new(credentials),
                clock,
                storage.clone(),
            )),
            storage,
        )
    }

    async fn wait_for_state(service: &QQMusicAuthService, expected: &str) {
        for _ in 0..1_000 {
            if service.snapshot().await.state_name() == expected {
                return;
            }
            tokio::task::yield_now().await;
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
            if service.snapshot().await.state_name() == expected {
                return;
            }
        }
        panic!(
            "state did not converge: expected {expected}, got {}",
            service.snapshot().await.state_name()
        );
    }

    async fn wait_for_notification(notification: &Notify) {
        let notified = notification.notified();
        tokio::pin!(notified);
        for _ in 0..1_000 {
            tokio::select! {
                _ = &mut notified => return,
                _ = tokio::task::yield_now() => {}
            }
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            tokio::select! {
                _ = &mut notified => return,
                _ = tokio::time::sleep(Duration::from_millis(5)) => {}
            }
        }
        panic!("notification did not arrive");
    }

    #[tokio::test]
    async fn phone_login_sends_normalized_number_and_promotes_verified_session() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.push_phone_code_outcome(Ok(PhoneAuthCodeOutcome::Sent));
        protocol.push_phone_authorize_result(Ok(session("phone-success")));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        let sent = service
            .send_phone_login_code("138 0013-8000", 86)
            .await
            .expect("send phone code");
        assert_eq!(sent.status, PhoneLoginCodeStatus::Sent);
        let attempt_id = sent.attempt_id.expect("attempt");
        assert!(sent.expires_at_ms.is_some());
        assert_eq!(
            service.snapshot().await.state_name(),
            "waiting-for-confirmation"
        );
        assert_eq!(
            protocol
                .phone_send_calls
                .lock()
                .expect("phone send call lock")
                .as_slice(),
            &[("13800138000".to_owned(), 86)]
        );

        let verified = service
            .complete_phone_login(&attempt_id, " 123456 ")
            .await
            .expect("verify phone code");
        assert_eq!(verified.state_name(), "authenticated");
        assert_eq!(
            protocol
                .phone_authorize_calls
                .lock()
                .expect("phone authorize call lock")
                .as_slice(),
            &[("13800138000".to_owned(), "123456".to_owned())]
        );
        assert!(credentials.load(ACTIVE_SESSION).unwrap().is_some());
    }

    #[tokio::test]
    async fn phone_login_keeps_attempt_for_invalid_code_retry() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.push_phone_code_outcome(Ok(PhoneAuthCodeOutcome::Sent));
        protocol.push_phone_authorize_result(Err(QQMusicError::VerificationCodeInvalid));
        protocol.push_phone_authorize_result(Ok(session("phone-retry")));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        let sent = service
            .send_phone_login_code("13800138000", 86)
            .await
            .expect("send phone code");
        let attempt_id = sent.attempt_id.expect("attempt");

        assert!(matches!(
            service.complete_phone_login(&attempt_id, "000000").await,
            Err(QQMusicError::VerificationCodeInvalid)
        ));
        assert_eq!(
            service.snapshot().await.state_name(),
            "waiting-for-confirmation"
        );
        let verified = service
            .complete_phone_login(&attempt_id, "123456")
            .await
            .expect("retry verification");
        assert_eq!(verified.state_name(), "authenticated");
    }

    #[tokio::test]
    async fn phone_login_validates_inputs_before_contacting_the_protocol() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.push_phone_code_outcome(Ok(PhoneAuthCodeOutcome::Sent));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        for phone in ["", "12ab", "1234", "123456789012345678901"] {
            assert!(matches!(
                service.send_phone_login_code(phone, 86).await,
                Err(QQMusicError::InvalidRequest)
            ));
        }
        assert!(matches!(
            service.send_phone_login_code("13800138000", 0).await,
            Err(QQMusicError::InvalidRequest)
        ));
        assert!(protocol
            .phone_send_calls
            .lock()
            .expect("phone send call lock")
            .is_empty());

        let sent = service
            .send_phone_login_code("13800138000", 86)
            .await
            .expect("send phone code");
        let attempt_id = sent.attempt_id.expect("attempt");
        for code in ["", "123", "12ab", "123456789"] {
            assert!(matches!(
                service.complete_phone_login(&attempt_id, code).await,
                Err(QQMusicError::InvalidRequest)
            ));
        }
        assert!(protocol
            .phone_authorize_calls
            .lock()
            .expect("phone authorize call lock")
            .is_empty());
    }

    #[tokio::test]
    async fn phone_login_surfaces_captcha_and_frequency_without_creating_an_attempt() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        protocol.push_phone_code_outcome(Ok(PhoneAuthCodeOutcome::CaptchaRequired {
            security_url: Some("https://captcha.example.test/verify".to_owned()),
        }));
        let captcha = service
            .send_phone_login_code("13800138000", 86)
            .await
            .expect("captcha result");
        assert_eq!(captcha.status, PhoneLoginCodeStatus::CaptchaRequired);
        assert_eq!(
            captcha.security_url.as_deref(),
            Some("https://captcha.example.test/verify")
        );
        assert!(captcha.attempt_id.is_none());
        assert_eq!(service.snapshot().await.state_name(), "guest");

        protocol.push_phone_code_outcome(Ok(PhoneAuthCodeOutcome::FrequencyLimited));
        let frequency = service
            .send_phone_login_code("13800138000", 86)
            .await
            .expect("frequency result");
        assert_eq!(frequency.status, PhoneLoginCodeStatus::FrequencyLimited);
        assert!(frequency.attempt_id.is_none());
        assert_eq!(service.snapshot().await.state_name(), "guest");

        protocol.push_phone_code_outcome(Ok(PhoneAuthCodeOutcome::CaptchaRequired {
            security_url: Some("http://captcha.example.test/verify".to_owned()),
        }));
        assert!(matches!(
            service.send_phone_login_code("13800138000", 86).await,
            Err(QQMusicError::MalformedResponse)
        ));
        assert_eq!(service.snapshot().await.state_name(), "protocol-error");
    }

    #[tokio::test(start_paused = true)]
    async fn phone_login_attempt_expires_without_verification() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.push_phone_code_outcome(Ok(PhoneAuthCodeOutcome::Sent));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        let sent = service
            .send_phone_login_code("13800138000", 86)
            .await
            .expect("send phone code");
        assert_eq!(sent.status, PhoneLoginCodeStatus::Sent);
        tokio::time::advance(Duration::from_millis(MAX_ATTEMPT_MS + 1)).await;
        wait_for_state(&service, "expired").await;
    }

    #[test]
    fn phone_security_url_accepts_only_bounded_https_targets() {
        assert_eq!(
            validate_phone_security_url(" https://captcha.example.test/verify ").unwrap(),
            "https://captcha.example.test/verify"
        );
        for rejected in [
            "",
            "http://captcha.example.test/verify",
            "javascript:alert(1)",
            "https://user:pass@captcha.example.test/verify",
        ] {
            assert!(validate_phone_security_url(rejected).is_err(), "{rejected}");
        }
    }

    #[tokio::test]
    async fn mobile_worker_waits_for_suback_and_streams_scan_before_terminal() {
        use qqmusic_api::{
            models::login::{QRCodeLoginEvents, QRLoginResult},
            modules::login::MobileLoginEvent,
        };
        let (connected_tx, connected_rx) = oneshot::channel();
        let (subscribe_tx, subscribe_rx) = oneshot::channel();
        let (finish_tx, finish_rx) = oneshot::channel();
        let cancellation = CancellationToken::new();
        let worker_cancellation = cancellation.clone();
        let starts = Arc::new(AtomicU64::new(0));
        let observed_starts = starts.clone();
        let pending = tokio::spawn(async move {
            MobileAuthWorker::start(
                worker_cancellation,
                Duration::from_secs(30),
                Arc::new(super::super::clock::SystemClock),
                move |observer| async move {
                    observed_starts.fetch_add(1, Ordering::AcqRel);
                    observer(MobileLoginEvent::Connected);
                    connected_tx.send(()).unwrap();
                    subscribe_rx.await.unwrap();
                    observer(MobileLoginEvent::Subscribed);
                    observer(MobileLoginEvent::Scanned);
                    finish_rx.await.unwrap();
                    Ok(vec![QRLoginResult {
                        event: QRCodeLoginEvents::Refuse,
                        credential: None,
                    }])
                },
            )
            .await
        });
        connected_rx.await.unwrap();
        assert!(
            !pending.is_finished(),
            "CONNACK alone must not expose the QR"
        );
        subscribe_tx.send(()).unwrap();
        let worker = pending.await.unwrap().expect("subscribed worker");
        assert!(matches!(
            worker.next(cancellation.clone()).await,
            Ok(AuthPollResult::WaitingForConfirmation)
        ));
        assert_eq!(starts.load(Ordering::Acquire), 1);
        finish_tx.send(()).unwrap();
        assert!(matches!(
            worker.next(cancellation.clone()).await,
            Ok(AuthPollResult::Rejected)
        ));
        assert!(matches!(
            worker.next(cancellation).await,
            Err(QQMusicError::Protocol)
        ));
        assert_eq!(
            starts.load(Ordering::Acquire),
            1,
            "a consumed worker cannot restart"
        );
    }

    #[tokio::test]
    async fn mobile_worker_failure_before_subscription_does_not_publish_an_actionable_qr() {
        let result = MobileAuthWorker::start(
            CancellationToken::new(),
            Duration::from_secs(30),
            Arc::new(super::super::clock::SystemClock),
            |observer| async move {
                observer(qqmusic_api::modules::login::MobileLoginEvent::Connected);
                Err(qqmusic_api::QmError::Network(qqmusic_api::NetworkError {
                    kind: qqmusic_api::NetworkErrorKind::Connect,
                    message: "synthetic failure".into(),
                }))
            },
        )
        .await;
        assert!(matches!(result, Err(QQMusicError::Offline)));
    }

    #[tokio::test(start_paused = true)]
    async fn mobile_worker_subscription_deadline_and_cancellation_are_bounded() {
        for cancelled in [false, true] {
            let cancellation = CancellationToken::new();
            let task_cancellation = cancellation.clone();
            let pending = tokio::spawn(async move {
                MobileAuthWorker::start(
                    task_cancellation,
                    Duration::from_secs(2),
                    Arc::new(super::super::clock::SystemClock),
                    |_| async move { std::future::pending().await },
                )
                .await
            });
            tokio::task::yield_now().await;
            if cancelled {
                cancellation.cancel();
            } else {
                tokio::time::advance(Duration::from_secs(3)).await;
            }
            let result = pending.await.unwrap();
            if cancelled {
                assert!(matches!(result, Err(QQMusicError::Cancelled)));
            } else {
                assert!(matches!(result, Err(QQMusicError::Timeout)));
            }
        }
    }

    fn refreshable_login_credential() -> qqmusic_api::Credential {
        qqmusic_api::Credential {
            musicid: 1_000_000_001,
            str_musicid: "1000000001".to_owned(),
            musickey: "SYNTHETIC_LOGIN_KEY".to_owned(),
            openid: "SYNTHETIC_OPENID".to_owned(),
            access_token: "SYNTHETIC_ACCESS_TOKEN".to_owned(),
            refresh_token: "SYNTHETIC_REFRESH_TOKEN".to_owned(),
            refresh_key: "SYNTHETIC_REFRESH_KEY".to_owned(),
            unionid: "SYNTHETIC_UNIONID".to_owned(),
            musickey_create_time: 1_700_000_000,
            key_expires_in: 3_600,
            expired_at: 7_200,
            login_type: 2,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn mobile_login_retains_refresh_material_through_promotion_and_cold_restore() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let candidate = crate::qmapi::credential::session_from_login_credential(
            &refreshable_login_credential(),
            1_700_000_000_000,
        )
        .expect("login");
        service
            .promote_session(service.generation(), CancellationToken::new(), candidate)
            .await
            .expect("promote login");
        let legacy = credentials.value(ACTIVE_SESSION).expect("legacy session");
        assert!(!legacy.contains("SYNTHETIC_REFRESH"));
        assert!(!legacy.contains("SYNTHETIC_ACCESS"));
        let restarted = auth_service(protocol, Arc::clone(&credentials));
        restarted.restore().await.expect("cold restore");
        let raw: Value = serde_json::from_str(
            &credentials
                .value(crate::qmapi::credential::CREDENTIAL_V2)
                .expect("credential v2"),
        )
        .expect("credential JSON");
        assert!(raw.to_string().contains("SYNTHETIC_REFRESH_KEY"));
    }

    #[tokio::test]
    async fn revalidation_refreshes_expired_and_early_rejected_keys_without_logging_out() {
        for locally_expired in [true, false] {
            let protocol = Arc::new(FakeProtocol::new(Vec::new()));
            let credentials = Arc::new(RecordingCredentialStore::default());
            let clock = Arc::new(ManualClock::new(1_700_000_000_000));
            let clock_dyn: Arc<dyn Clock> = clock.clone();
            let (service, _) =
                auth_service_with_clock(Arc::clone(&protocol), Arc::clone(&credentials), clock_dyn);
            let credential = refreshable_login_credential();
            let candidate = crate::qmapi::credential::session_from_login_credential(
                &credential,
                clock.now_ms(),
            )
            .expect("login");
            let scope = candidate.account_cache_scope.clone();
            service
                .promote_session(service.generation(), CancellationToken::new(), candidate)
                .await
                .expect("promote");
            let generation = service.generation();
            if locally_expired {
                clock.advance(3_600_001);
            } else {
                protocol.fail_validation(QQMusicError::AuthenticationExpired);
            }
            let mut refreshed = credential;
            refreshed.musickey = "SYNTHETIC_RENEWED_KEY".to_owned();
            refreshed.musickey_create_time = (clock.now_ms() / 1_000) as i64;
            *protocol.refresh_result.lock().expect("refresh result") = Some(Ok(refreshed));

            service.revalidate().await.expect("silent renewal");

            let current = service.current_session().await.expect("renewed session");
            assert!(current.cookie_header.contains("SYNTHETIC_RENEWED_KEY"));
            assert!(current.account_cache_scope == scope);
            assert_eq!(
                current.expires_at_ms,
                (clock.now_ms() / 1_000 + 3_600) * 1_000
            );
            assert_eq!(service.generation(), generation);
            assert_eq!(service.snapshot().await.state_name(), "authenticated");
            assert_eq!(protocol.refresh_count.load(Ordering::Acquire), 1);
            let persisted: SessionRecord =
                serde_json::from_str(&credentials.value(ACTIVE_SESSION).expect("legacy"))
                    .expect("session JSON");
            assert_eq!(persisted.cookie_header, current.cookie_header);
            assert_eq!(persisted.expires_at_ms, current.expires_at_ms);
        }
    }

    #[tokio::test]
    async fn transient_renewal_failures_keep_login_and_stored_refresh_material() {
        for error in [
            QQMusicError::Offline,
            QQMusicError::Timeout,
            QQMusicError::RateLimited,
        ] {
            let protocol = Arc::new(FakeProtocol::new(Vec::new()));
            let credentials = Arc::new(RecordingCredentialStore::default());
            let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
            let candidate = crate::qmapi::credential::session_from_login_credential(
                &refreshable_login_credential(),
                1_700_000_000_000,
            )
            .expect("login");
            service
                .promote_session(service.generation(), CancellationToken::new(), candidate)
                .await
                .expect("promote");
            let before = service.snapshot().await;
            let legacy = credentials.value(ACTIVE_SESSION);
            let primary = credentials.value(crate::qmapi::credential::CREDENTIAL_V2);
            let expected_code = error.code();
            protocol.fail_validation(QQMusicError::AuthenticationExpired);
            *protocol.refresh_result.lock().expect("refresh result") = Some(Err(error));
            assert_eq!(
                service
                    .revalidate()
                    .await
                    .err()
                    .expect("transient error")
                    .code(),
                expected_code
            );
            assert!(service.snapshot().await == before);
            assert!(service.current_session().await.is_some());
            assert_eq!(credentials.value(ACTIVE_SESSION), legacy);
            assert_eq!(
                credentials.value(crate::qmapi::credential::CREDENTIAL_V2),
                primary
            );
        }
    }

    #[test]
    fn only_explicit_qr_refusal_maps_to_rejected() {
        use qqmusic_api::models::login::{QRCodeLoginEvents, QRLoginResult};
        for event in [
            QRCodeLoginEvents::Scan,
            QRCodeLoginEvents::Conf,
            QRCodeLoginEvents::Done,
        ] {
            assert!(mobile_terminal_result(
                vec![QRLoginResult {
                    event,
                    credential: None
                }],
                0
            )
            .is_err());
        }
        assert!(matches!(
            mobile_terminal_result(
                vec![QRLoginResult {
                    event: QRCodeLoginEvents::Timeout,
                    credential: None
                }],
                0
            ),
            Ok(AuthPollResult::Expired)
        ));
        assert!(matches!(
            mobile_terminal_result(
                vec![QRLoginResult {
                    event: QRCodeLoginEvents::Refuse,
                    credential: None
                }],
                0
            ),
            Ok(AuthPollResult::Rejected)
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::AuthenticationExpired),
            AccountState::ProtocolError { .. }
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::AuthorizationRejected),
            AccountState::Rejected { .. }
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::Storage),
            AccountState::ProtocolError { .. }
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::Offline),
            AccountState::NetworkError { .. }
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::Timeout),
            AccountState::NetworkError { .. }
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::RateLimited),
            AccountState::NetworkError { .. }
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::Cancelled),
            AccountState::Cancelled { .. }
        ));
        assert!(matches!(
            error_state("synthetic-attempt", &QQMusicError::Protocol),
            AccountState::ProtocolError { .. }
        ));
    }

    #[test]
    fn sanitized_auth_fixtures_contain_no_secret_material() {
        for fixture in [
            include_str!("../../tests/fixtures/qqmusic/account/auth-waiting.json"),
            include_str!("../../tests/fixtures/qqmusic/account/auth-confirmed.json"),
            include_str!("../../tests/fixtures/qqmusic/account/profile.json"),
        ] {
            let lower = fixture.to_ascii_lowercase();
            for forbidden in [
                "qm_keyst",
                "qrsig",
                "ptqrtoken",
                "set-cookie",
                "authorization",
                "cookie:",
            ] {
                assert!(!lower.contains(forbidden));
            }
            serde_json::from_str::<Value>(fixture).expect("fixture JSON");
        }
    }

    #[test]
    fn challenge_validation_is_mime_and_size_bounded() {
        let valid = AuthChallenge {
            qr_bytes: vec![1],
            mime_type: "image/png; charset=binary".to_owned(),
            poll_secret: "synthetic".to_owned(),
            expires_at_ms: 100,
            mobile_launch_url: None,
            mobile_worker: None,
        };
        assert!(validate_challenge(&valid).is_ok());
        let invalid = AuthChallenge {
            qr_bytes: vec![0; MAX_QR_BYTES + 1],
            mime_type: "image/svg+xml".to_owned(),
            poll_secret: "synthetic".to_owned(),
            expires_at_ms: 100,
            mobile_launch_url: None,
            mobile_worker: None,
        };
        assert!(validate_challenge(&invalid).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn qr_flow_clears_image_when_scanned_and_on_terminal_state() {
        let protocol = Arc::new(FakeProtocol::new(vec![
            AuthPollResult::WaitingForScan,
            AuthPollResult::WaitingForConfirmation,
            AuthPollResult::Expired,
        ]));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        let started = service.start().await.expect("start");
        assert_eq!(started.state_name(), "waiting-for-scan");
        assert!(started.qr_image_data_uri().is_some());
        let serialized = serde_json::to_string(&started).expect("snapshot JSON");
        assert!(!serialized.contains("synthetic-poll-secret"));
        assert!(!serialized.contains("pollSecret"));
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        tokio::time::advance(Duration::from_millis(1_600)).await;
        wait_for_state(&service, "waiting-for-confirmation").await;
        assert!(service.snapshot().await.qr_image_data_uri().is_none());
        assert_eq!(service.challenge_bytes_for_test().await, Some(Vec::new()));
        tokio::time::advance(Duration::from_millis(1_600)).await;
        wait_for_state(&service, "expired").await;
        assert!(service.snapshot().await.qr_image_data_uri().is_none());
        assert!(service.challenge_bytes_for_test().await.is_none());
    }

    #[tokio::test]
    async fn mobile_start_exposes_only_the_bounded_app_handoff_and_qr_fallback() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        let started = service.start_mobile().await.expect("mobile start");
        let serialized = serde_json::to_string(&started).expect("mobile snapshot JSON");
        assert_eq!(started.state_name(), "waiting-for-scan");
        assert!(started.qr_image_data_uri().is_some());
        assert!(serialized.contains(
            "\"launchUrl\":\"https://y.qq.com/m/client/qr_code_login/authorize.html?qrcode_id=synthetic\""
        ));
        assert!(!serialized.contains("synthetic-poll-secret"));

        service
            .cancel(started.attempt_id().expect("attempt"))
            .await
            .expect("cancel mobile attempt");
    }

    #[tokio::test(start_paused = true)]
    async fn mobile_app_handoff_survives_the_short_interactive_owner_lease() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.hold_poll();
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        let started = service.start_mobile().await.expect("mobile start");
        wait_for_notification(&protocol.poll_entered).await;
        tokio::time::advance(Duration::from_secs(8)).await;
        assert_eq!(service.snapshot().await.state_name(), "waiting-for-scan");
        assert!(service.has_active_owner());

        service
            .cancel(started.attempt_id().expect("attempt"))
            .await
            .expect("cancel mobile attempt");
    }

    #[tokio::test(start_paused = true)]
    async fn mobile_app_handoff_reports_disconnect_without_assuming_event_replay() {
        let protocol = Arc::new(FakeProtocol::new(vec![AuthPollResult::Confirmed(session(
            "mobile-reconnected",
        ))]));
        protocol.fail_poll(QQMusicError::Offline);
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        service.start_mobile().await.expect("mobile start");
        for _ in 0..20 {
            if protocol.poll_count.load(Ordering::Acquire) >= 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
        wait_for_state(&service, "network-error").await;
        tokio::time::advance(Duration::from_millis(MIN_POLL_INTERVAL_MS + 1)).await;
        assert_eq!(service.snapshot().await.state_name(), "network-error");
        assert_eq!(protocol.poll_count.load(Ordering::Acquire), 1);
        assert!(service.challenge_bytes_for_test().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn owner_lease_expiry_cancels_poll_and_releases_all_qr_material() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.hold_poll();
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );
        service.start().await.expect("start");
        tokio::time::advance(Duration::from_secs(8)).await;
        wait_for_state(&service, "cancelled").await;
        assert!(service.challenge_bytes_for_test().await.is_none());
        assert!(service.poll_task_is_cancelled().await);
    }

    #[tokio::test]
    async fn official_oauth_callback_exchanges_only_the_code_and_promotes_the_session() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );
        let launch = service
            .start_oauth(OAuthLoginProvider::Qq)
            .await
            .expect("OAuth start");
        assert_eq!(launch.snapshot.state_name(), "waiting-for-confirmation");
        assert!(launch.snapshot.qr_image_data_uri().is_none());
        let state = launch
            .authorization_url
            .query_pairs()
            .find_map(|(key, value)| (key == "state").then(|| value.into_owned()))
            .expect("state");
        let callback = Url::parse(&format!(
            "https://y.qq.com/portal/wx_redirect.html?login_type=1&surl=https%3A%2F%2Fy.qq.com%2F&code=SYNTHETIC_CODE&state={state}"
        ))
        .expect("callback URL");

        let authenticated = service
            .complete_oauth_callback(&launch.attempt_id, OAuthLoginProvider::Qq, callback)
            .await
            .expect("OAuth completion");

        assert_eq!(authenticated.state_name(), "authenticated");
        assert!(!service.has_active_owner());
        assert!(service.active_attempt.lock().await.is_none());
        assert_eq!(
            *protocol.oauth_exchange.lock().expect("OAuth exchange lock"),
            Some((OAuthLoginProvider::Qq, "SYNTHETIC_CODE".to_owned()))
        );
    }

    #[tokio::test]
    async fn oauth_state_mismatch_fails_closed_without_exchanging_or_persisting() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let launch = service
            .start_oauth(OAuthLoginProvider::Wechat)
            .await
            .expect("OAuth start");
        let callback = Url::parse(
            "https://y.qq.com/portal/wx_redirect.html?login_type=2&surl=https%3A%2F%2Fy.qq.com%2F&code=SYNTHETIC_CODE&state=attacker",
        )
        .expect("callback URL");

        assert!(service
            .complete_oauth_callback(&launch.attempt_id, OAuthLoginProvider::Wechat, callback,)
            .await
            .is_err());
        assert_eq!(service.snapshot().await.state_name(), "protocol-error");
        assert!(protocol
            .oauth_exchange
            .lock()
            .expect("OAuth exchange lock")
            .is_none());
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials.value(STAGING_SESSION).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn oauth_owner_lease_expiry_cancels_a_window_without_a_live_dialog() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let service = auth_service(protocol, Arc::new(RecordingCredentialStore::default()));
        service
            .start_oauth(OAuthLoginProvider::Qq)
            .await
            .expect("OAuth start");

        tokio::time::advance(Duration::from_secs(8)).await;
        wait_for_state(&service, "cancelled").await;
        assert!(!service.has_active_owner());
        assert!(service.active_attempt.lock().await.is_none());
    }

    #[tokio::test]
    async fn synchronous_owner_loss_invalidates_generation_before_delayed_poll_returns() {
        let protocol = Arc::new(FakeProtocol::new(vec![AuthPollResult::Confirmed(session(
            "late-owner",
        ))]));
        protocol.hold_poll();
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        service.start().await.expect("start");
        wait_for_notification(&protocol.poll_entered).await;
        let before = service.generation();

        assert!(service.has_active_owner());
        assert!(service.cancel_login_owner_on_runtime(
            "navigation-started",
            &tokio::runtime::Handle::current(),
        ));
        assert!(service.generation() > before);
        assert!(!service.has_active_owner());
        protocol.poll_release.notify_waiters();

        wait_for_state(&service, "cancelled").await;
        assert!(service.challenge_bytes_for_test().await.is_none());
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials.value(STAGING_SESSION).is_none());
    }

    #[tokio::test]
    async fn owner_loss_at_final_promotion_boundary_rolls_back_candidate() {
        let protocol = Arc::new(FakeProtocol::new(vec![AuthPollResult::Confirmed(session(
            "late-promotion",
        ))]));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let barrier = service.set_lifecycle_barrier(LifecycleBoundary::BeforePublish);
        service.start().await.expect("start");
        wait_for_notification(&barrier.entered).await;

        assert!(service.has_active_owner());
        assert!(service.cancel_login_owner_on_runtime(
            "main-window-destroyed",
            &tokio::runtime::Handle::current(),
        ));
        barrier.release.notify_one();

        wait_for_state(&service, "cancelled").await;
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert_ne!(service.snapshot().await.state_name(), "authenticated");
    }

    #[tokio::test]
    async fn successful_owner_release_keeps_the_authenticated_generation_token_live() {
        let protocol = Arc::new(FakeProtocol::new(vec![AuthPollResult::Confirmed(session(
            "authenticated-owner",
        ))]));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );
        service.start().await.expect("start");
        wait_for_state(&service, "authenticated").await;

        let (_, token) = service.capture_generation();
        assert!(!token.is_cancelled());
        assert!(!service.has_active_owner());
    }

    #[tokio::test]
    async fn invalid_challenge_releases_attempt_and_publishes_protocol_error() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.return_invalid_challenge();
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );

        assert!(service.start().await.is_err());
        assert_eq!(service.snapshot().await.state_name(), "protocol-error");
        assert!(service.challenge_bytes_for_test().await.is_none());
        assert!(service.poll_task_is_cancelled().await);
    }

    #[tokio::test]
    async fn refresh_requires_the_current_or_last_terminal_attempt_id() {
        let protocol = Arc::new(FakeProtocol::new(vec![AuthPollResult::Expired]));
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );
        let first = service.start().await.expect("first start");
        let first_id = first.attempt_id().expect("first attempt").to_owned();
        wait_for_state(&service, "expired").await;

        assert!(service.refresh(Some("stale-attempt")).await.is_err());
        assert_eq!(service.snapshot().await.state_name(), "expired");
        let refreshed = service
            .refresh(Some(&first_id))
            .await
            .expect("terminal refresh");
        assert_eq!(refreshed.state_name(), "waiting-for-scan");
        assert_ne!(refreshed.attempt_id(), Some(first_id.as_str()));
        assert!(service.refresh(Some("stale-attempt")).await.is_err());
        assert_eq!(
            service.snapshot().await.attempt_id(),
            refreshed.attempt_id()
        );
    }

    #[tokio::test]
    async fn cancelled_generation_rejects_late_confirmation() {
        let protocol = Arc::new(FakeProtocol::new(vec![AuthPollResult::Confirmed(session(
            "candidate",
        ))]));
        protocol.hold_poll();
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let started = service.start().await.expect("start");
        wait_for_notification(&protocol.poll_entered).await;

        service
            .cancel(started.attempt_id().expect("attempt"))
            .await
            .expect("cancel");
        protocol.poll_release.notify_waiters();
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }

        assert_eq!(service.snapshot().await.state_name(), "cancelled");
        assert_eq!(credentials.value(ACTIVE_SESSION), None);
    }

    #[tokio::test(start_paused = true)]
    async fn heartbeat_extends_only_the_matching_owner_lease() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.hold_poll();
        let service = auth_service(
            Arc::clone(&protocol),
            Arc::new(RecordingCredentialStore::default()),
        );
        let started = service.start().await.expect("start");
        wait_for_notification(&protocol.poll_entered).await;
        assert_eq!(protocol.poll_count.load(Ordering::Acquire), 1);
        tokio::time::advance(Duration::from_secs(6)).await;
        service
            .heartbeat(
                started.attempt_id().expect("attempt"),
                started.owner_lease_id().expect("owner lease"),
            )
            .await
            .expect("heartbeat");
        assert!(service.heartbeat("wrong", "wrong").await.is_err());
        tokio::time::advance(Duration::from_secs(2)).await;
        assert_eq!(service.snapshot().await.state_name(), "waiting-for-scan");
        assert_eq!(
            protocol.poll_count.load(Ordering::Acquire),
            1,
            "renewing ownership must not reconnect an in-flight MQTT poll",
        );
        tokio::time::advance(Duration::from_secs(6)).await;
        wait_for_state(&service, "cancelled").await;
    }

    #[tokio::test]
    async fn confirmation_stages_reads_validates_promotes_reads_then_publishes() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        let snapshot = service
            .complete_confirmation(session("candidate"))
            .await
            .expect("promotion");

        assert_eq!(snapshot.state_name(), "authenticated");
        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 2);
        assert_eq!(
            credentials.operations(),
            [
                "load:qqmusic-session",
                "load:qqmusic-credential-v2",
                "save:qqmusic-session-staging",
                "load:qqmusic-session-staging",
                "save:qqmusic-session",
                "load:qqmusic-session",
                "save:qqmusic-credential-v2",
                "load:qqmusic-credential-v2",
                "delete:qqmusic-session-staging",
            ]
        );
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert!(credentials.value(ACTIVE_SESSION).is_some());
    }

    #[tokio::test]
    async fn playback_epoch_guard_tracks_account_scope_changes_and_logout() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(protocol, credentials);

        service
            .complete_confirmation(session("first"))
            .await
            .expect("first promotion");
        let first = service
            .capture_account_context()
            .await
            .expect("first context");
        let first_guard = PlaybackEpochGuard::account_bound(
            first.epoch.playback_epoch(),
            first.cancellation,
            service.playback_epoch_clock(),
        );
        first_guard.validate().expect("first epoch is current");

        service
            .complete_confirmation(session("second"))
            .await
            .expect("second promotion");
        assert_eq!(first_guard.validate(), Err(PlaybackSourceError::Cancelled));
        let second = service
            .capture_account_context()
            .await
            .expect("second context");
        let second_guard = PlaybackEpochGuard::account_bound(
            second.epoch.playback_epoch(),
            second.cancellation,
            service.playback_epoch_clock(),
        );
        second_guard.validate().expect("second epoch is current");

        service.logout().await.expect("logout");
        assert_eq!(second_guard.validate(), Err(PlaybackSourceError::Cancelled));
    }

    #[tokio::test]
    async fn active_save_that_writes_then_errors_restores_and_verifies_prior_value() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::PartialActiveSave,
        ));
        let prior = serde_json::to_string(&session("prior")).expect("prior JSON");
        credentials.seed(ACTIVE_SESSION, prior.clone());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let before = service.snapshot().await;

        assert!(service
            .complete_confirmation(session("candidate"))
            .await
            .is_err());

        assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior));
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert!(service.snapshot().await == before);
        let operations = credentials.operations();
        let last_save = operations
            .iter()
            .rposition(|operation| operation == "save:qqmusic-session")
            .expect("active rollback save");
        assert!(operations[last_save + 1..]
            .iter()
            .any(|operation| operation == "load:qqmusic-session"));
    }

    #[tokio::test]
    async fn partial_active_save_without_prior_leaves_active_absent() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::PartialActiveSave,
        ));
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        assert!(service
            .complete_confirmation(session("candidate"))
            .await
            .is_err());

        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert_ne!(service.snapshot().await.state_name(), "authenticated");
    }

    #[tokio::test]
    async fn active_readback_failure_restores_prior_session_and_projection() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::ActiveReadback,
        ));
        let prior = serde_json::to_string(&session("prior")).expect("prior JSON");
        credentials.seed(ACTIVE_SESSION, prior.clone());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let before = service.snapshot().await;

        assert!(service
            .complete_confirmation(session("candidate"))
            .await
            .is_err());

        assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior));
        assert!(service.snapshot().await == before);
        assert!(credentials.value(STAGING_SESSION).is_none());
    }

    #[tokio::test]
    async fn partial_v2_save_rolls_back_both_credential_slots() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::PartialV2Save,
        ));
        let prior_legacy = serde_json::to_string(&session("prior")).expect("prior JSON");
        let prior_v2 = "prior-v2-opaque-bytes".to_owned();
        credentials.seed(ACTIVE_SESSION, prior_legacy.clone());
        credentials.seed(crate::qmapi::credential::CREDENTIAL_V2, prior_v2.clone());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        assert!(service
            .complete_confirmation(session("candidate"))
            .await
            .is_err());

        assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior_legacy));
        assert_eq!(
            credentials.value(crate::qmapi::credential::CREDENTIAL_V2),
            Some(prior_v2)
        );
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert_ne!(service.snapshot().await.state_name(), "authenticated");
    }

    #[tokio::test]
    async fn partial_staging_save_is_cleaned_without_touching_active() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::StagingSave,
        ));
        let prior = serde_json::to_string(&session("prior")).expect("prior JSON");
        credentials.seed(ACTIVE_SESSION, prior.clone());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        assert!(service
            .complete_confirmation(session("candidate"))
            .await
            .is_err());

        assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior));
        assert!(credentials.value(STAGING_SESSION).is_none());
    }

    #[tokio::test]
    async fn staging_delete_failure_after_active_write_rolls_back_prior_session() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::StagingDelete,
        ));
        let prior = serde_json::to_string(&session("prior")).expect("prior JSON");
        credentials.seed(ACTIVE_SESSION, prior.clone());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        assert!(service
            .complete_confirmation(session("candidate"))
            .await
            .is_err());

        assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior));
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert_ne!(service.snapshot().await.state_name(), "authenticated");
    }

    #[tokio::test]
    async fn logout_interleaving_with_staged_validation_cannot_resurrect_candidate() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.block_validation(2);
        let credentials = Arc::new(RecordingCredentialStore::default());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let promoting = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.complete_confirmation(session("candidate")).await })
        };
        wait_for_notification(&protocol.validation_entered).await;
        let logging_out = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.logout().await })
        };
        while service.generation() == 0 {
            tokio::task::yield_now().await;
        }
        protocol.validation_release.notify_waiters();

        assert!(promoting.await.expect("promotion joins").is_err());
        assert_eq!(
            logging_out
                .await
                .expect("logout joins")
                .expect("logout")
                .state_name(),
            "guest"
        );
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert_eq!(service.snapshot().await.state_name(), "guest");
    }

    #[tokio::test]
    async fn logout_interleaving_with_restore_cannot_publish_stale_session() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.block_validation(1);
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("prior")).expect("session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let restoring = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.restore().await })
        };
        wait_for_notification(&protocol.validation_entered).await;
        let logging_out = {
            let service = Arc::clone(&service);
            tokio::spawn(async move { service.logout().await })
        };
        while service.generation() == 0 {
            tokio::task::yield_now().await;
        }
        protocol.validation_release.notify_waiters();

        assert!(restoring.await.expect("restore joins").is_err());
        assert_eq!(
            logging_out
                .await
                .expect("logout joins")
                .expect("logout")
                .state_name(),
            "guest"
        );
        assert_eq!(service.snapshot().await.state_name(), "guest");
        assert!(credentials.value(ACTIVE_SESSION).is_none());
    }

    #[tokio::test]
    async fn restore_validates_before_authenticated_and_maps_invalid_material_to_reauth() {
        let valid_protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let valid_credentials = Arc::new(RecordingCredentialStore::default());
        valid_credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("valid")).expect("session JSON"),
        );
        let valid = auth_service(valid_protocol, valid_credentials);
        valid.restore().await.expect("valid restore");
        assert_eq!(valid.snapshot().await.state_name(), "authenticated");

        let malformed_protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let malformed_credentials = Arc::new(RecordingCredentialStore::default());
        malformed_credentials.seed(ACTIVE_SESSION, "not-json".to_owned());
        let malformed = auth_service(malformed_protocol, malformed_credentials);
        assert!(malformed.restore().await.is_err());
        assert_eq!(
            malformed.snapshot().await.state_name(),
            "reauthentication-required"
        );

        let expired_protocol = Arc::new(FakeProtocol::new(Vec::new()));
        expired_protocol.fail_validation(QQMusicError::AuthenticationExpired);
        let expired_credentials = Arc::new(RecordingCredentialStore::default());
        let mut expired_session = session("expired");
        expired_session.expires_at_ms = 1_600_000_000_000;
        expired_credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&expired_session).expect("expired session JSON"),
        );
        let expired = auth_service(
            Arc::clone(&expired_protocol),
            Arc::clone(&expired_credentials),
        );
        assert!(expired.restore().await.is_err());
        assert_eq!(
            expired.snapshot().await.state_name(),
            "reauthentication-required"
        );
        assert_eq!(expired_protocol.validation_count.load(Ordering::Acquire), 1);
        let unchanged: SessionRecord = serde_json::from_str(
            &expired_credentials
                .value(ACTIVE_SESSION)
                .expect("expired source remains available for reauthentication"),
        )
        .expect("legacy session JSON");
        assert_eq!(unchanged.expires_at_ms, 1_600_000_000_000);
        assert!(expired_credentials
            .value(crate::qmapi::credential::CREDENTIAL_V2)
            .is_none());
    }

    #[tokio::test]
    async fn revalidate_refreshes_an_authenticated_snapshot_without_changing_identity_generation() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("refreshable")).expect("session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), credentials);
        let restored = service.restore().await.expect("restore");
        let generation = service.generation();

        let refreshed = service.revalidate().await.expect("revalidate");

        assert_eq!(refreshed.state_name(), "authenticated");
        assert_eq!(refreshed.revision, restored.revision + 1);
        assert_eq!(service.generation(), generation);
        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 2);
    }

    #[tokio::test]
    async fn revalidate_renews_an_elapsed_local_lease_instead_of_dropping_login() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let now_ms = 1_700_000_000_000;
        let clock = Arc::new(ManualClock::new(now_ms));
        let mut expiring = session("elapsed-local-lease");
        expiring.expires_at_ms = now_ms + 1_000;
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&expiring).expect("session JSON"),
        );
        let clock_dyn: Arc<dyn Clock> = clock.clone();
        let (service, _) =
            auth_service_with_clock(Arc::clone(&protocol), Arc::clone(&credentials), clock_dyn);
        service.restore().await.expect("initial restore");
        clock.advance(1_001);

        let renewed = service
            .revalidate()
            .await
            .expect("elapsed lease is restored and validated online");

        assert_eq!(renewed.state_name(), "authenticated");
        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 2);
        assert!(
            service
                .current_session()
                .await
                .expect("renewed active session")
                .expires_at_ms
                > now_ms + 1_001
        );
        assert!(credentials.value(ACTIVE_SESSION).is_some());
        assert!(credentials
            .operations()
            .iter()
            .all(|operation| operation != "delete:qqmusic-session"));
    }

    #[tokio::test]
    async fn elapsed_local_lease_keeps_login_on_transient_revalidation_failures() {
        for error in [
            QQMusicError::Offline,
            QQMusicError::Timeout,
            QQMusicError::RateLimited,
        ] {
            let expected_code = error.code();
            let protocol = Arc::new(FakeProtocol::new(Vec::new()));
            let credentials = Arc::new(RecordingCredentialStore::default());
            let now_ms = 1_700_000_000_000;
            let clock = Arc::new(ManualClock::new(now_ms));
            let mut expiring = session(expected_code);
            expiring.expires_at_ms = now_ms + 1_000;
            credentials.seed(
                ACTIVE_SESSION,
                serde_json::to_string(&expiring).expect("session JSON"),
            );
            let clock_dyn: Arc<dyn Clock> = clock.clone();
            let (service, _) =
                auth_service_with_clock(Arc::clone(&protocol), Arc::clone(&credentials), clock_dyn);
            let restored = service.restore().await.expect("initial restore");
            clock.advance(1_001);
            protocol.fail_validation(error);

            let failure = match service.revalidate().await {
                Err(error) => error,
                Ok(_) => panic!("expected transient revalidation failure"),
            };

            assert_eq!(failure.code(), expected_code);
            assert!(service.snapshot().await == restored);
            assert!(service.current_session().await.is_some());
            assert!(credentials.value(ACTIVE_SESSION).is_some());
            assert!(credentials
                .operations()
                .iter()
                .all(|operation| operation != "delete:qqmusic-session"));
        }
    }

    #[tokio::test]
    async fn one_auth_rejection_followed_by_a_transient_error_keeps_login() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("edge-rejection")).expect("session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        let restored = service.restore().await.expect("restore");
        protocol.fail_validations([QQMusicError::AuthenticationExpired, QQMusicError::Offline]);

        assert!(matches!(
            service.revalidate().await,
            Err(QQMusicError::Offline)
        ));
        assert!(service.snapshot().await == restored);
        assert!(service.current_session().await.is_some());
        assert!(credentials.value(ACTIVE_SESSION).is_some());
        assert!(credentials
            .operations()
            .iter()
            .all(|operation| operation != "delete:qqmusic-session"));
    }

    #[tokio::test]
    async fn confirmed_auth_rejection_requires_login_and_removes_rejected_credentials() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("confirmed-expiry")).expect("session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        service.restore().await.expect("restore");
        let active_before = credentials
            .value(ACTIVE_SESSION)
            .expect("legacy credential");
        let v2_before = credentials
            .value(crate::qmapi::credential::CREDENTIAL_V2)
            .expect("v2 credential");
        protocol.fail_validations([
            QQMusicError::AuthenticationExpired,
            QQMusicError::AuthenticationExpired,
        ]);

        assert!(matches!(
            service.revalidate().await,
            Err(QQMusicError::AuthenticationExpired)
        ));
        assert_eq!(
            service.snapshot().await.state_name(),
            "reauthentication-required"
        );
        assert!(service.current_session().await.is_none());
        assert!(!active_before.is_empty());
        assert!(!v2_before.is_empty());
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials
            .value(crate::qmapi::credential::CREDENTIAL_V2)
            .is_none());
        assert!(credentials
            .operations()
            .iter()
            .any(|operation| operation == "delete:qqmusic-session"));
    }

    #[tokio::test]
    async fn transient_revalidation_failure_keeps_the_authenticated_snapshot() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("offline-refresh")).expect("session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), credentials);
        let restored = service.restore().await.expect("restore");
        protocol.fail_validation(QQMusicError::Offline);

        assert!(matches!(
            service.revalidate().await,
            Err(QQMusicError::Offline)
        ));
        assert_eq!(service.snapshot().await.revision, restored.revision);
        assert_eq!(service.snapshot().await.state_name(), "authenticated");
    }

    #[tokio::test]
    async fn locally_expired_session_is_revalidated_and_renewed() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let mut expired_session = session("expired-but-valid");
        expired_session.expires_at_ms = 1_600_000_000_000;
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&expired_session).expect("expired session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        service
            .restore()
            .await
            .expect("online revalidation succeeds");

        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 1);
        let current = service.current_session().await.expect("current session");
        assert_eq!(
            current.expires_at_ms,
            1_700_000_000_000 + FALLBACK_SESSION_LIFETIME_MS
        );
        let persisted: SessionRecord = serde_json::from_str(
            &credentials
                .value(ACTIVE_SESSION)
                .expect("renewed legacy session"),
        )
        .expect("legacy session JSON");
        assert_eq!(persisted.expires_at_ms, current.expires_at_ms);
    }

    #[tokio::test]
    async fn restore_v2_write_failure_rolls_back_both_slots() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::PartialV2Save,
        ));
        let mut expired = session("expired-rollback");
        expired.expires_at_ms = 1_600_000_000_000;
        let prior_legacy = serde_json::to_string(&expired).expect("legacy JSON");
        let prior_v2 = "malformed-prior-v2".to_owned();
        credentials.seed(ACTIVE_SESSION, prior_legacy.clone());
        credentials.seed(crate::qmapi::credential::CREDENTIAL_V2, prior_v2.clone());
        let service = auth_service(protocol, Arc::clone(&credentials));

        assert!(matches!(
            service.restore().await,
            Err(QQMusicError::Storage)
        ));

        assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior_legacy));
        assert_eq!(
            credentials.value(crate::qmapi::credential::CREDENTIAL_V2),
            Some(prior_v2)
        );
        assert_eq!(
            service.snapshot().await.state_name(),
            "secure-store-unavailable"
        );
        assert!(service.current_session().await.is_none());
    }

    #[tokio::test]
    async fn revalidate_retries_restore_after_a_transient_credential_load_failure() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::ActiveLoadOnce,
        ));
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("recoverable")).expect("legacy session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        assert!(matches!(
            service.restore().await,
            Err(QQMusicError::Storage)
        ));
        assert_eq!(
            service.snapshot().await.state_name(),
            "secure-store-unavailable"
        );
        assert!(credentials.value(ACTIVE_SESSION).is_some());

        let recovered = service
            .revalidate()
            .await
            .expect("a later refresh retries credential restore");
        assert_eq!(recovered.state_name(), "authenticated");
        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 1);
    }

    #[tokio::test]
    async fn revalidate_retries_a_network_interrupted_startup_restore() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.fail_validation(QQMusicError::Offline);
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("network-recoverable")).expect("legacy session JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        assert!(matches!(
            service.restore().await,
            Err(QQMusicError::Offline)
        ));
        assert_eq!(service.snapshot().await.state_name(), "network-error");
        assert!(credentials.value(ACTIVE_SESSION).is_some());

        let recovered = service
            .revalidate()
            .await
            .expect("a later refresh retries the startup restore");
        assert_eq!(recovered.state_name(), "authenticated");
        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 2);
    }

    #[tokio::test]
    async fn legacy_fallback_preserves_matching_v2_refresh_material() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.fail_validation(QQMusicError::Offline);
        let credentials = Arc::new(RecordingCredentialStore::default());
        let matching = session("matching");
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&matching).expect("legacy JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        crate::qmapi::credential::persist_v2(&service.credentials, &matching)
            .await
            .expect("seed v2");
        let raw = credentials
            .value(crate::qmapi::credential::CREDENTIAL_V2)
            .expect("v2");
        let mut value: Value = serde_json::from_str(&raw).expect("v2 JSON");
        let preserved_scope = "fedcba9876543210fedcba9876543210";
        value["accountCacheScope"] = json!(preserved_scope);
        let accounts = value
            .pointer_mut("/libraryStore/accounts")
            .and_then(Value::as_object_mut)
            .expect("accounts");
        let credential = accounts.values_mut().next().expect("current credential");
        credential["refresh_token"] = json!("SYNTHETIC_REFRESH_TOKEN");
        credential["refresh_key"] = json!("SYNTHETIC_REFRESH_KEY");
        credentials.seed(
            crate::qmapi::credential::CREDENTIAL_V2,
            serde_json::to_string(&value).expect("v2 JSON"),
        );

        service.restore().await.expect("legacy fallback succeeds");

        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 2);
        assert_eq!(
            service
                .current_session()
                .await
                .expect("current session")
                .account_cache_scope
                .as_str(),
            preserved_scope
        );
        let legacy: SessionRecord =
            serde_json::from_str(&credentials.value(ACTIVE_SESSION).expect("updated legacy"))
                .expect("legacy session JSON");
        assert_eq!(legacy.account_cache_scope.as_str(), preserved_scope);
        let raw = credentials
            .value(crate::qmapi::credential::CREDENTIAL_V2)
            .expect("updated v2");
        let value: Value = serde_json::from_str(&raw).expect("updated v2 JSON");
        assert_eq!(
            value.get("accountCacheScope").and_then(Value::as_str),
            Some(preserved_scope)
        );
        let credential = value
            .pointer("/libraryStore/accounts")
            .and_then(Value::as_object)
            .and_then(|accounts| accounts.values().next())
            .expect("current credential");
        assert_eq!(
            credential.get("refresh_token").and_then(Value::as_str),
            Some("SYNTHETIC_REFRESH_TOKEN")
        );
        assert_eq!(
            credential.get("refresh_key").and_then(Value::as_str),
            Some("SYNTHETIC_REFRESH_KEY")
        );
    }

    #[tokio::test]
    async fn restore_prefers_valid_v2_and_syncs_the_legacy_fallback() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("legacy")).expect("legacy JSON"),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
        crate::qmapi::credential::persist_v2(&service.credentials, &session("primary"))
            .await
            .expect("seed v2");

        service.restore().await.expect("restore");

        let current = service.current_session().await.expect("current session");
        assert!(current.cookie_header.contains("SYNTHETIC_primary"));
        let legacy: SessionRecord = serde_json::from_str(
            &credentials
                .value(ACTIVE_SESSION)
                .expect("legacy fallback was synchronized"),
        )
        .expect("legacy fallback JSON");
        assert!(legacy.cookie_header.contains("SYNTHETIC_primary"));
    }

    #[tokio::test]
    async fn malformed_v2_falls_back_to_validated_legacy_and_is_rebuilt() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("legacy-fallback")).expect("legacy JSON"),
        );
        credentials.seed(
            crate::qmapi::credential::CREDENTIAL_V2,
            "not-json".to_owned(),
        );
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        service.restore().await.expect("legacy fallback restore");

        let current = service.current_session().await.expect("current session");
        assert!(current.cookie_header.contains("SYNTHETIC_legacy-fallback"));
        let rebuilt = credentials
            .value(crate::qmapi::credential::CREDENTIAL_V2)
            .expect("v2 rebuilt");
        assert_ne!(rebuilt, "not-json");
        assert!(rebuilt.contains("SYNTHETIC_legacy-fallback"));
    }

    #[tokio::test]
    async fn restore_recovers_encrypted_uin_from_a_legacy_session_cookie() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let mut legacy = session("legacy-euin");
        legacy.encrypted_uin = None;
        legacy
            .cookie_header
            .push_str("; euin=SANITIZED_ENCRYPTED_UIN");
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&legacy).expect("legacy session JSON"),
        );
        let service = auth_service(protocol, credentials);

        service.restore().await.expect("legacy session restores");

        assert_eq!(
            service
                .current_session()
                .await
                .and_then(|session| session.encrypted_uin),
            Some("SANITIZED_ENCRYPTED_UIN".to_owned())
        );
    }

    #[tokio::test]
    async fn restore_maps_offline_validation_to_network_error_without_profile() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.fail_validation(QQMusicError::Offline);
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("offline")).expect("session JSON"),
        );
        let service = auth_service(protocol, credentials);

        assert!(service.restore().await.is_err());
        assert_eq!(service.snapshot().await.state_name(), "network-error");
        assert!(service.current_session().await.is_none());
    }

    #[tokio::test]
    async fn restore_keeps_transient_legacy_error_over_primary_rejection() {
        for legacy_error in [QQMusicError::Offline, QQMusicError::Timeout] {
            let expected_code = legacy_error.code();
            let protocol = Arc::new(FakeProtocol::new(Vec::new()));
            protocol.fail_validations([QQMusicError::AuthenticationExpired, legacy_error]);
            let credentials = Arc::new(RecordingCredentialStore::default());
            let legacy = session("legacy-transient");
            let prior_legacy = serde_json::to_string(&legacy).expect("legacy JSON");
            credentials.seed(ACTIVE_SESSION, prior_legacy.clone());
            let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
            crate::qmapi::credential::persist_v2(
                &service.credentials,
                &session("primary-rejected"),
            )
            .await
            .expect("seed v2");
            let prior_v2 = credentials
                .value(crate::qmapi::credential::CREDENTIAL_V2)
                .expect("v2");

            let error = match service.restore().await {
                Err(error) => error,
                Ok(_) => panic!("restore must fail"),
            };

            assert_eq!(error.code(), expected_code);
            assert_eq!(protocol.validation_count.load(Ordering::Acquire), 2);
            assert_eq!(service.snapshot().await.state_name(), "network-error");
            assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior_legacy));
            assert_eq!(
                credentials.value(crate::qmapi::credential::CREDENTIAL_V2),
                Some(prior_v2)
            );
        }
    }

    #[tokio::test]
    async fn malformed_v2_and_offline_legacy_stays_a_network_error() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        protocol.fail_validation(QQMusicError::Offline);
        let credentials = Arc::new(RecordingCredentialStore::default());
        let legacy = session("legacy-offline");
        let prior_legacy = serde_json::to_string(&legacy).expect("legacy JSON");
        let prior_v2 = "not-json".to_owned();
        credentials.seed(ACTIVE_SESSION, prior_legacy.clone());
        credentials.seed(crate::qmapi::credential::CREDENTIAL_V2, prior_v2.clone());
        let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));

        let error = match service.restore().await {
            Err(error) => error,
            Ok(_) => panic!("restore must fail"),
        };

        assert!(matches!(error, QQMusicError::Offline));
        assert_eq!(protocol.validation_count.load(Ordering::Acquire), 1);
        assert_eq!(service.snapshot().await.state_name(), "network-error");
        assert_eq!(credentials.value(ACTIVE_SESSION), Some(prior_legacy));
        assert_eq!(
            credentials.value(crate::qmapi::credential::CREDENTIAL_V2),
            Some(prior_v2)
        );
    }

    #[tokio::test]
    async fn logout_and_successful_promotion_clear_only_the_current_account_scope() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let (service, storage) =
            auth_service_with_storage(Arc::clone(&protocol), Arc::clone(&credentials));
        let candidate = session("candidate");
        let other = session("other");
        let candidate_key = AccountCache::favorites_key(&candidate.account_cache_scope, None);
        let other_key = AccountCache::favorites_key(&other.account_cache_scope, None);
        storage
            .put_json("qqmusic:home", "metadata", &vec!["guest"], 60_000)
            .expect("guest cache write");
        storage
            .put_json(&candidate_key, "qqmusic-account", &vec!["private"], 60_000)
            .expect("old account cache write");
        storage
            .put_json(&other_key, "qqmusic-account", &vec!["other"], 60_000)
            .expect("other account cache write");

        service
            .complete_confirmation(candidate.clone())
            .await
            .expect("promotion");
        assert!(storage
            .get_json::<Vec<String>>(&candidate_key, true)
            .expect("account cache read")
            .is_none());
        assert!(storage
            .get_json::<Vec<String>>(&other_key, true)
            .expect("other account cache read")
            .is_some());
        assert!(storage
            .get_json::<Vec<String>>("qqmusic:home", true)
            .expect("guest cache read")
            .is_some());

        storage
            .put_json(
                &candidate_key,
                "qqmusic-account",
                &vec!["new-private"],
                60_000,
            )
            .expect("new account cache write");
        service.logout().await.expect("logout");
        assert!(storage
            .get_json::<Vec<String>>(&candidate_key, true)
            .expect("account cache read")
            .is_none());
        assert!(storage
            .get_json::<Vec<String>>(&other_key, true)
            .expect("other account cache read")
            .is_some());
        assert!(storage
            .get_json::<Vec<String>>("qqmusic:home", true)
            .expect("guest cache read")
            .is_some());
    }

    #[tokio::test]
    async fn logout_continues_cleanup_and_never_publishes_guest_on_credential_delete_failure() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::with_fault(
            CredentialFault::StagingDeleteAlways,
        ));
        credentials.seed(STAGING_SESSION, "stale-stage".to_owned());
        let active_session = session("active");
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&active_session).expect("active session JSON"),
        );
        let (service, storage) = auth_service_with_storage(protocol, Arc::clone(&credentials));
        let active_key = AccountCache::favorites_key(&active_session.account_cache_scope, None);
        storage
            .put_json(&active_key, ACCOUNT_CACHE_KIND, &vec!["private"], 60_000)
            .expect("account cache write");

        assert!(service.logout().await.is_err());
        assert_eq!(
            service.snapshot().await.state_name(),
            "secure-store-unavailable"
        );
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(storage
            .get_json::<Vec<String>>(&active_key, true)
            .expect("account cache read")
            .is_none());
        assert!(credentials
            .operations()
            .iter()
            .any(|operation| operation == "delete:qqmusic-session"));
    }

    #[tokio::test]
    async fn cache_only_logout_failure_publishes_guest_but_returns_error() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        credentials.seed(
            ACTIVE_SESSION,
            serde_json::to_string(&session("active")).expect("active session JSON"),
        );
        let (service, storage) = auth_service_with_storage(protocol, Arc::clone(&credentials));
        storage.fail_provider_cache_batch_after_for_test(1);

        assert!(service.logout().await.is_err());
        assert_eq!(service.snapshot().await.state_name(), "guest");
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials.value(STAGING_SESSION).is_none());
    }

    #[tokio::test]
    async fn promotion_rolls_back_active_when_old_account_cache_cannot_be_cleared() {
        let protocol = Arc::new(FakeProtocol::new(Vec::new()));
        let credentials = Arc::new(RecordingCredentialStore::default());
        let (service, storage) = auth_service_with_storage(protocol, Arc::clone(&credentials));
        storage.fail_provider_cache_batch_after_for_test(1);

        assert!(service
            .complete_confirmation(session("candidate"))
            .await
            .is_err());
        assert!(credentials.value(ACTIVE_SESSION).is_none());
        assert!(credentials.value(STAGING_SESSION).is_none());
        assert_ne!(service.snapshot().await.state_name(), "authenticated");
    }

    #[tokio::test]
    async fn logout_at_every_promotion_boundary_removes_candidate_without_publishing_it() {
        let boundaries = [
            LifecycleBoundary::CandidateValidated,
            LifecycleBoundary::BeforeStagingSave,
            LifecycleBoundary::AfterStagingSave,
            LifecycleBoundary::AfterStagingReadback,
            LifecycleBoundary::AfterStagedValidation,
            LifecycleBoundary::BeforeActiveSave,
            LifecycleBoundary::AfterActiveSave,
            LifecycleBoundary::AfterActiveReadback,
            LifecycleBoundary::AfterStagingDelete,
            LifecycleBoundary::BeforePublish,
        ];
        for boundary in boundaries {
            let protocol = Arc::new(FakeProtocol::new(Vec::new()));
            let credentials = Arc::new(RecordingCredentialStore::default());
            let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
            let barrier = service.set_lifecycle_barrier(boundary);
            let promoting = {
                let service = Arc::clone(&service);
                tokio::spawn(
                    async move { service.complete_confirmation(session("candidate")).await },
                )
            };
            wait_for_notification(&barrier.entered).await;
            let generation = service.generation();
            let logging_out = {
                let service = Arc::clone(&service);
                tokio::spawn(async move { service.logout().await })
            };
            while service.generation() == generation {
                tokio::task::yield_now().await;
            }
            assert_ne!(service.snapshot().await.state_name(), "authenticated");
            barrier.release.notify_one();

            assert!(promoting.await.expect("promotion joins").is_err());
            assert_eq!(
                logging_out
                    .await
                    .expect("logout joins")
                    .expect("logout")
                    .state_name(),
                "guest"
            );
            assert!(credentials.value(ACTIVE_SESSION).is_none());
            assert!(credentials.value(STAGING_SESSION).is_none());
            assert!(service.current_session().await.is_none());
            assert_eq!(service.snapshot().await.state_name(), "guest");
        }
    }

    #[tokio::test]
    async fn logout_at_every_restore_boundary_prevents_stale_publication() {
        for boundary in [
            LifecycleBoundary::RestoreActiveLoaded,
            LifecycleBoundary::RestoreValidated,
            LifecycleBoundary::RestoreBeforePublish,
        ] {
            let protocol = Arc::new(FakeProtocol::new(Vec::new()));
            let credentials = Arc::new(RecordingCredentialStore::default());
            credentials.seed(
                ACTIVE_SESSION,
                serde_json::to_string(&session("prior")).expect("session JSON"),
            );
            let service = auth_service(Arc::clone(&protocol), Arc::clone(&credentials));
            let barrier = service.set_lifecycle_barrier(boundary);
            let restoring = {
                let service = Arc::clone(&service);
                tokio::spawn(async move { service.restore().await })
            };
            wait_for_notification(&barrier.entered).await;
            let generation = service.generation();
            let logging_out = {
                let service = Arc::clone(&service);
                tokio::spawn(async move { service.logout().await })
            };
            while service.generation() == generation {
                tokio::task::yield_now().await;
            }
            barrier.release.notify_one();

            assert!(restoring.await.expect("restore joins").is_err());
            assert_eq!(
                logging_out
                    .await
                    .expect("logout joins")
                    .expect("logout")
                    .state_name(),
                "guest"
            );
            assert!(service.current_session().await.is_none());
            assert!(credentials.value(ACTIVE_SESSION).is_none());
            assert_eq!(service.snapshot().await.state_name(), "guest");
        }
    }

    #[derive(Clone)]
    struct ObservedTransportRequest {
        max_response_bytes: Option<usize>,
        operation: &'static str,
        retry: RetryClass,
        redirects: RedirectMode,
        host: String,
        path: String,
        body: Option<Value>,
        has_cookie: bool,
        has_empty_cookie: bool,
        has_json_content_type: bool,
        has_qq_origin: bool,
    }

    struct ScriptedTransport {
        responses: Mutex<VecDeque<Result<TransportResponse, QQMusicError>>>,
        requests: Mutex<Vec<ObservedTransportRequest>>,
    }

    #[async_trait]
    impl QqTransport for ScriptedTransport {
        async fn execute(
            &self,
            request: TransportRequest,
        ) -> Result<TransportResponse, QQMusicError> {
            self.requests.lock().await.push(ObservedTransportRequest {
                max_response_bytes: request.max_response_bytes,
                operation: request.operation,
                retry: request.retry,
                redirects: request.redirects,
                host: request.url.host_str().unwrap_or_default().to_owned(),
                path: request.url.path().to_owned(),
                body: request
                    .body
                    .as_deref()
                    .and_then(|body| serde_json::from_slice(body).ok()),
                has_cookie: request
                    .headers
                    .get(header::COOKIE)
                    .is_some_and(|value| !value.is_empty()),
                has_empty_cookie: request
                    .headers
                    .get(header::COOKIE)
                    .is_some_and(|value| value.is_empty()),
                has_json_content_type: request
                    .headers
                    .get(header::CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| value.starts_with("application/json")),
                has_qq_origin: request
                    .headers
                    .get(header::ORIGIN)
                    .and_then(|value| value.to_str().ok())
                    == Some("https://y.qq.com"),
            });
            self.responses
                .lock()
                .await
                .pop_front()
                .unwrap_or(Err(QQMusicError::Protocol))
        }
    }

    fn response(
        status: StatusCode,
        url: &str,
        headers: HeaderMap,
        body: impl Into<Vec<u8>>,
    ) -> Result<TransportResponse, QQMusicError> {
        Ok(TransportResponse {
            status,
            final_url: Url::parse(url).expect("fixture URL"),
            headers,
            body: body.into(),
        })
    }

    fn headers(values: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in values {
            headers.append(
                header::HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        headers
    }

    #[tokio::test]
    async fn qr_create_requires_a_bounded_image_and_extracts_only_the_poll_secret() {
        let transport = Arc::new(ScriptedTransport {
            responses: Mutex::new(
                vec![
                    response(
                        StatusCode::OK,
                        "https://ssl.ptlogin2.qq.com/ptqrshow",
                        headers(&[
                            ("content-type", "image/png"),
                            ("set-cookie", "qrsig=SYNTHETIC_QR_SECRET; Secure; HttpOnly"),
                        ]),
                        b"synthetic-png".to_vec(),
                    ),
                    response(
                        StatusCode::OK,
                        "https://ssl.ptlogin2.qq.com/ptqrshow",
                        headers(&[
                            ("content-type", "text/html"),
                            ("set-cookie", "qrsig=SYNTHETIC_QR_SECRET; Secure"),
                        ]),
                        b"not-an-image".to_vec(),
                    ),
                    response(
                        StatusCode::OK,
                        "https://ssl.ptlogin2.qq.com/ptqrshow",
                        headers(&[
                            ("content-type", "image/png"),
                            ("set-cookie", "qrsig=SYNTHETIC_QR_SECRET; Secure"),
                        ]),
                        Vec::new(),
                    ),
                    response(
                        StatusCode::OK,
                        "https://ssl.ptlogin2.qq.com/ptqrshow",
                        headers(&[
                            ("content-type", "image/png"),
                            ("set-cookie", "qrsig=SYNTHETIC_QR_SECRET; Secure"),
                        ]),
                        vec![0; MAX_QR_BYTES + 1],
                    ),
                ]
                .into(),
            ),
            requests: Mutex::new(Vec::new()),
        });
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000_000));
        let protocol = TransportQQMusicAuthProtocol::new(transport.clone(), clock);

        let challenge = protocol
            .create_challenge(CancellationToken::new())
            .await
            .expect("valid challenge");
        assert_eq!(challenge.qr_bytes, b"synthetic-png");
        assert_eq!(challenge.mime_type, "image/png");
        assert_eq!(challenge.poll_secret, "SYNTHETIC_QR_SECRET");
        assert!(protocol
            .create_challenge(CancellationToken::new())
            .await
            .is_err());
        assert!(protocol
            .create_challenge(CancellationToken::new())
            .await
            .is_err());
        assert!(protocol
            .create_challenge(CancellationToken::new())
            .await
            .is_err());

        let requests = transport.requests.lock().await;
        assert!(requests.iter().all(|request| {
            request.operation == "auth.qq.create"
                && request.host == "ssl.ptlogin2.qq.com"
                && request.path == "/ptqrshow"
                && request.retry == RetryClass::SafeRead
                && request.redirects == RedirectMode::FollowValidated
        }));
    }

    #[tokio::test]
    async fn qr_poll_maps_all_selected_non_success_status_codes_without_retry() {
        let transport = Arc::new(ScriptedTransport {
            responses: Mutex::new(
                ["66", "67", "65", "68"]
                    .into_iter()
                    .map(|code| {
                        response(
                            StatusCode::OK,
                            "https://ssl.ptlogin2.qq.com/ptqrlogin",
                            HeaderMap::new(),
                            format!("ptuiCB('{code}','0','','0','synthetic');"),
                        )
                    })
                    .collect(),
            ),
            requests: Mutex::new(Vec::new()),
        });
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000_000));
        let protocol = TransportQQMusicAuthProtocol::new(transport.clone(), clock);
        let challenge = AuthChallenge {
            qr_bytes: Vec::new(),
            mime_type: String::new(),
            poll_secret: "SYNTHETIC_QR_SECRET".to_owned(),
            expires_at_ms: 1_800_000_000_000,
            mobile_launch_url: None,
            mobile_worker: None,
        };

        assert!(matches!(
            protocol
                .poll_challenge(&challenge, CancellationToken::new())
                .await,
            Ok(AuthPollResult::WaitingForScan)
        ));
        assert!(matches!(
            protocol
                .poll_challenge(&challenge, CancellationToken::new())
                .await,
            Ok(AuthPollResult::WaitingForConfirmation)
        ));
        assert!(matches!(
            protocol
                .poll_challenge(&challenge, CancellationToken::new())
                .await,
            Ok(AuthPollResult::Expired)
        ));
        assert!(matches!(
            protocol
                .poll_challenge(&challenge, CancellationToken::new())
                .await,
            Ok(AuthPollResult::Rejected)
        ));
        assert!(transport.requests.lock().await.iter().all(|request| {
            request.operation == "auth.qq.poll"
                && request.retry == RetryClass::AuthPoll
                && request.redirects == RedirectMode::ReturnResponse
        }));
    }

    #[tokio::test]
    async fn selected_qq_flow_uses_manual_exchange_and_returns_validatable_session() {
        let transport = Arc::new(ScriptedTransport {
            responses: Mutex::new(
                vec![
                    response(
                        StatusCode::OK,
                        "https://ssl.ptlogin2.qq.com/ptqrlogin",
                        headers(&[("set-cookie", "pt_login_sig=SYNTHETIC; Secure")]),
                        "ptuiCB('0','0','https://ssl.ptlogin2.graph.qq.com/check_sig?uin=1000000001&ptsigx=SYNTHETIC_SIG&s_url=x','0','ok');",
                    ),
                    response(
                        StatusCode::FOUND,
                        "https://ssl.ptlogin2.graph.qq.com/check_sig",
                        headers(&[
                            ("location", "https://graph.qq.com/oauth2.0/login_jump"),
                            ("set-cookie", "p_skey=SYNTHETIC_P_SKEY; Secure; HttpOnly"),
                        ]),
                        Vec::new(),
                    ),
                    response(
                        StatusCode::FOUND,
                        "https://graph.qq.com/oauth2.0/authorize",
                        headers(&[(
                            "location",
                            "https://y.qq.com/portal/wx_redirect.html?login_type=1&surl=https%3A%2F%2Fy.qq.com%2F&code=SYNTHETIC_CODE&state=state",
                        )]),
                        Vec::new(),
                    ),
                    response(
                        StatusCode::OK,
                        "https://u.y.qq.com/cgi-bin/musicu.fcg",
                        HeaderMap::new(),
                        serde_json::to_vec(&json!({
                            "code": 0,
                            "req": {
                                "code": 0,
                                "data": {
                                    "musicid": 1000000001_u64,
                                    "musickey": "SYNTHETIC_MUSIC_KEY",
                                    "musickeyCreateTime": 1_700_000_000_u64,
                                    "keyExpiresIn": 86_400_u64
                                }
                            }
                        }))
                        .expect("login response"),
                    ),
                    response(
                        StatusCode::OK,
                        "https://u.y.qq.com/cgi-bin/musicu.fcg",
                        HeaderMap::new(),
                        include_str!("../../tests/fixtures/qqmusic/account/profile.json"),
                    ),
                    response(
                        StatusCode::OK,
                        "https://u.y.qq.com/cgi-bin/musicu.fcg",
                        HeaderMap::new(),
                        include_str!(
                            "../../tests/fixtures/qqmusic/account/entitlement-vip.json"
                        ),
                    ),
                ]
                .into(),
            ),
            requests: Mutex::new(Vec::new()),
        });
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000_000));
        let protocol = TransportQQMusicAuthProtocol::new(transport.clone(), clock);
        let challenge = AuthChallenge {
            qr_bytes: Vec::new(),
            mime_type: String::new(),
            poll_secret: "SYNTHETIC_QR_SECRET".to_owned(),
            expires_at_ms: 1_800_000_000_000,
            mobile_launch_url: None,
            mobile_worker: None,
        };

        let confirmed = protocol
            .poll_challenge(&challenge, CancellationToken::new())
            .await
            .expect("poll");
        let AuthPollResult::Confirmed(session) = confirmed else {
            panic!("expected confirmed session");
        };
        assert_eq!(session.uin, "1000000001");
        assert_eq!(session.version, SESSION_VERSION);
        assert!(session.cookie_header.contains("qqmusic_key="));
        assert!(session.cookie_header.contains("qm_keyst="));
        assert!(!session.cookie_header.contains("qrsig="));
        assert!(!session.cookie_header.contains("pt_login_sig="));
        assert_eq!(session.account_cache_scope.as_str().len(), 32);
        let validated = protocol
            .validate_session(&session, CancellationToken::new())
            .await
            .expect("validate");
        assert_eq!(validated.profile.nickname, "Synthetic Listener");
        assert_eq!(
            validated.profile.avatar_url.as_deref(),
            Some("https://thirdwx.qlogo.cn/synthetic-avatar.png")
        );
        assert_eq!(validated.profile.masked_identity, "10******01");
        assert_eq!(validated.entitlement.tier, EntitlementTier::GreenDiamond);
        assert_eq!(validated.entitlement.membership, MembershipState::Active);
        assert_eq!(
            validated.entitlement.observed_maximum_quality,
            Some(AudioQuality::Lossless)
        );

        let requests = transport.requests.lock().await;
        assert_eq!(requests.len(), 6);
        assert_eq!(requests[0].operation, "auth.qq.poll");
        assert_eq!(requests[0].retry, RetryClass::AuthPoll);
        assert_eq!(requests[0].redirects, RedirectMode::ReturnResponse);
        assert_eq!(requests[1].host, "ssl.ptlogin2.graph.qq.com");
        assert_eq!(requests[1].path, "/check_sig");
        assert_eq!(requests[2].redirects, RedirectMode::ReturnResponse);
        assert_eq!(requests[3].host, "u.y.qq.com");
        assert_eq!(requests[4].operation, "auth.session.validate");
        assert_eq!(requests[4].host, "u.y.qq.com");
        assert_eq!(requests[4].path, "/cgi-bin/musicu.fcg");
        assert!(requests[4].has_cookie);
        assert!(requests[4].has_json_content_type);
        assert!(requests[4].has_qq_origin);
        assert_eq!(
            requests[4]
                .body
                .as_ref()
                .and_then(|body| body
                    .pointer("/req_0/module")
                    .or_else(|| body.pointer("/req/module")))
                .and_then(Value::as_str),
            Some("userInfo.BaseUserInfoServer")
        );
        assert_eq!(
            requests[4]
                .body
                .as_ref()
                .and_then(|body| body
                    .pointer("/req_0/method")
                    .or_else(|| body.pointer("/req/method")))
                .and_then(Value::as_str),
            Some("get_user_baseinfo_v2")
        );
        assert_eq!(requests[5].operation, "auth.entitlement.validate");
        assert_eq!(requests[5].host, "u.y.qq.com");
        assert_eq!(requests[5].path, "/cgi-bin/musicu.fcg");
        assert_eq!(requests[5].retry, RetryClass::SafeRead);
        assert_eq!(requests[5].redirects, RedirectMode::FollowValidated);
        assert!(requests[5].has_cookie);
        assert!(requests[5].has_json_content_type);
        assert!(requests[5].has_qq_origin);
        assert_eq!(
            requests[5]
                .body
                .as_ref()
                .and_then(|body| body
                    .pointer("/req_0/module")
                    .or_else(|| body.pointer("/req/module")))
                .and_then(Value::as_str),
            Some("VipLogin.VipLoginInter")
        );
        assert_eq!(
            requests[5]
                .body
                .as_ref()
                .and_then(|body| body
                    .pointer("/req_0/method")
                    .or_else(|| body.pointer("/req/method")))
                .and_then(Value::as_str),
            Some("vip_login_base")
        );
    }

    #[tokio::test]
    async fn oauth_exchange_rejects_invalid_code_and_cancellation_before_host_transport() {
        let transport = Arc::new(ScriptedTransport {
            responses: Mutex::new(VecDeque::new()),
            requests: Mutex::new(Vec::new()),
        });
        let protocol = TransportQQMusicAuthProtocol::new(
            transport.clone(),
            Arc::new(ManualClock::new(1_700_000_000_000)),
        );
        for code in ["", "bad\ncode"] {
            assert!(matches!(
                protocol
                    .exchange_oauth_code(OAuthLoginProvider::Qq, code, CancellationToken::new())
                    .await,
                Err(QQMusicError::Protocol)
            ));
        }
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(
            protocol
                .exchange_oauth_code(OAuthLoginProvider::Wechat, "SYNTHETIC_CODE", cancelled)
                .await,
            Err(QQMusicError::Cancelled)
        ));
        assert!(transport.requests.lock().await.is_empty());
    }

    #[tokio::test]
    async fn oauth_exchange_business_failure_is_not_user_refusal_or_a_session() {
        let transport=Arc::new(ScriptedTransport {
            responses:Mutex::new(vec![response(StatusCode::OK,"https://u.y.qq.com/cgi-bin/musicu.fcg",HeaderMap::new(),
                br#"{"code":0,"req":{"code":12345,"data":{"musickey":"SYNTHETIC_UNTRUSTED_KEY"}}}"#.to_vec())].into()),
            requests:Mutex::new(Vec::new()),
        });
        let protocol = TransportQQMusicAuthProtocol::new(
            transport.clone(),
            Arc::new(ManualClock::new(1_700_000_000_000)),
        );
        assert!(matches!(
            protocol
                .exchange_oauth_code(
                    OAuthLoginProvider::Qq,
                    "SYNTHETIC_CODE",
                    CancellationToken::new()
                )
                .await,
            Err(QQMusicError::Protocol)
        ));
        assert_eq!(transport.requests.lock().await.len(), 1);
    }

    #[tokio::test]
    async fn official_qq_and_wechat_codes_exchange_without_browser_cookies() {
        let login_response = || {
            response(
                StatusCode::OK,
                "https://u.y.qq.com/cgi-bin/musicu.fcg",
                HeaderMap::new(),
                serde_json::to_vec(&json!({
                    "code": 0,
                    "req": {
                        "code": 0,
                        "data": {
                            "str_musicid": "1000000001",
                            "musickey": "SYNTHETIC_MUSIC_KEY",
                            "musickeyCreateTime": 1_700_000_000_u64,
                            "keyExpiresIn": 86_400_u64
                        }
                    }
                }))
                .expect("login response"),
            )
        };
        let transport = Arc::new(ScriptedTransport {
            responses: Mutex::new(vec![login_response(), login_response()].into()),
            requests: Mutex::new(Vec::new()),
        });
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000_000));
        let protocol = TransportQQMusicAuthProtocol::new(transport.clone(), clock);

        for provider in [OAuthLoginProvider::Qq, OAuthLoginProvider::Wechat] {
            let session = protocol
                .exchange_oauth_code(provider, "SYNTHETIC_CODE", CancellationToken::new())
                .await
                .expect("OAuth code exchange");
            assert_eq!(session.uin, "1000000001");
            assert!(session
                .cookie_header
                .contains("qm_keyst=SYNTHETIC_MUSIC_KEY"));
        }

        let requests = transport.requests.lock().await;
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|request| {
            request.host == "u.y.qq.com"
                && request.path == "/cgi-bin/musicu.fcg"
                && request.retry == RetryClass::AuthPoll
                && request.redirects == RedirectMode::FollowValidated
                && !request.has_cookie
                && request.has_empty_cookie
                && request.max_response_bytes == Some(qqmusic_api::auth::MAX_OAUTH_RESPONSE_BYTES)
                && request.has_json_content_type
                && request.has_qq_origin
        }));
        assert_eq!(requests[0].operation, "auth.qq.exchange");
        assert_eq!(
            requests[0]
                .body
                .as_ref()
                .and_then(|body| body.pointer("/req/module"))
                .and_then(Value::as_str),
            Some("QQConnectLogin.LoginServer")
        );
        assert_eq!(
            requests[0]
                .body
                .as_ref()
                .and_then(|body| body.pointer("/comm/tmeLoginType"))
                .and_then(Value::as_i64),
            Some(2)
        );
        assert_eq!(requests[1].operation, "auth.wechat.exchange");
        assert_eq!(
            requests[1]
                .body
                .as_ref()
                .and_then(|body| body.pointer("/req/param/strAppid"))
                .and_then(Value::as_str),
            Some("wx48db31d50e334801")
        );
        assert_eq!(
            requests[1]
                .body
                .as_ref()
                .and_then(|body| body.pointer("/comm/tmeLoginType"))
                .and_then(Value::as_i64),
            Some(1)
        );
    }

    #[tokio::test]
    async fn entitlement_failure_is_conservative_but_cancellation_is_not_swallowed() {
        fn profile_response() -> Result<TransportResponse, QQMusicError> {
            response(
                StatusCode::OK,
                "https://u.y.qq.com/cgi-bin/musicu.fcg",
                HeaderMap::new(),
                include_str!("../../tests/fixtures/qqmusic/account/profile.json"),
            )
        }

        let session = SessionRecord {
            version: SESSION_VERSION,
            uin: "1000000001".to_owned(),
            encrypted_uin: None,
            cookie_header: "qqmusic_key=SYNTHETIC_MUSIC_KEY".to_owned(),
            expires_at_ms: 1_800_000_000_000,
            account_cache_scope: OpaqueAccountScope::parse("0123456789abcdef0123456789abcdef")
                .expect("scope"),
            login_credential: None,
        };
        let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(1_700_000_000_000));
        let degraded_transport = Arc::new(ScriptedTransport {
            responses: Mutex::new(
                vec![
                    profile_response(),
                    response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "https://u.y.qq.com/cgi-bin/musicu.fcg",
                        HeaderMap::new(),
                        Vec::new(),
                    ),
                ]
                .into(),
            ),
            requests: Mutex::new(Vec::new()),
        });
        let degraded = TransportQQMusicAuthProtocol::new(degraded_transport, Arc::clone(&clock))
            .validate_session(&session, CancellationToken::new())
            .await
            .expect("profile remains usable");
        assert_eq!(degraded.entitlement.tier, EntitlementTier::Unknown);
        assert_eq!(degraded.entitlement.membership, MembershipState::Unknown);
        assert_eq!(
            degraded.entitlement.permitted_qualities,
            vec![AudioQuality::Standard]
        );

        let cancelled_transport = Arc::new(ScriptedTransport {
            responses: Mutex::new(vec![profile_response(), Err(QQMusicError::Cancelled)].into()),
            requests: Mutex::new(Vec::new()),
        });
        let cancelled = TransportQQMusicAuthProtocol::new(cancelled_transport, clock)
            .validate_session(&session, CancellationToken::new())
            .await;
        assert!(matches!(cancelled, Err(QQMusicError::Cancelled)));
    }
}
