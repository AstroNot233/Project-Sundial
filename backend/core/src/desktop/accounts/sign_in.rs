//! Desktop sign-in requests and observations without the worker wire protocol.

use axlauncher_worker::{Cancellation, accounts::Action};

use super::{AccountId, AccountSnapshot, ChoiceId, LauncherId, Method, Profile, SignInProxy};

#[derive(Clone, Default)]
pub struct SignInCommit(pub(super) Cancellation);

impl SignInCommit {
    pub fn cancel(&self) {
        self.0.cancel();
    }

    pub fn is_pending(&self) -> bool {
        self.0.is_pending()
    }

    pub fn is_saving(&self) -> bool {
        self.0.is_saving()
    }
}

pub enum SignInRequest {
    Microsoft {
        launcher: LauncherId,
        method: Method,
        expected: Option<AccountId>,
        proxy: Option<SignInProxy>,
    },
    Yggdrasil {
        launcher: LauncherId,
        url: String,
        username: String,
        password: String,
        expected: Option<AccountId>,
    },
    Choose {
        choice: ChoiceId,
        profile: Profile,
    },
}

impl From<SignInRequest> for Action {
    fn from(request: SignInRequest) -> Self {
        match request {
            SignInRequest::Microsoft {
                launcher,
                method,
                expected,
                proxy,
            } => Self::Microsoft {
                launcher,
                method,
                expected,
                proxy,
            },
            SignInRequest::Yggdrasil {
                launcher,
                url,
                username,
                password,
                expected,
            } => Self::Yggdrasil {
                launcher,
                url,
                username,
                password,
                expected,
            },
            SignInRequest::Choose { choice, profile } => Self::Choose { choice, profile },
        }
    }
}

pub enum SignInStage {
    Browser { url: String },
    Device { url: String, code: String },
}

pub enum SignInOutcome {
    Saved(AccountSnapshot),
    Profiles {
        choice: ChoiceId,
        profiles: Vec<Profile>,
    },
}
