//! Stub plugin host used by reduced Core builds.

pub struct ExtensionHost;

impl ExtensionHost {
    pub fn open(_root: std::path::PathBuf) -> Result<Self, String> {
        Ok(Self)
    }

    pub(crate) fn open_for_app(
        root: std::path::PathBuf,
        _app_version: &str,
    ) -> Result<Self, String> {
        Self::open(root)
    }

    pub async fn restore_provider_accounts(&self) {}

    pub fn mark_clean_exit(&self) {}
    pub async fn prepare_app_restart(&self) -> Result<(), String> {
        Ok(())
    }
    pub fn cancel_app_restart(&self) {}
}
