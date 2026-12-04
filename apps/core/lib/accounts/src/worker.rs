use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use axlauncher_network::DnsResolution;
use axlauncher_network::auth::AuthHttp;
use axlauncher_network_spi::ServiceHost;
use axlauncher_network_spi::auth::AuthNetwork;
use axlauncher_spi::credentials::CredentialStore;
use axlauncher_storage::{DataDir, DataPath, SystemCredentials};
use axlauncher_worker::accounts::{
    AccountCommit, AccountKey, Action, Change, Command, CommittedChange, Identity, Reply,
    SelectionChange,
};
use axlauncher_worker::{Cancellation, Responder, serve};
use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::accounts::{AccountError, AccountService, LaunchIdentity, SignInCommit, yggdrasil};

mod login;

#[allow(
    unsafe_code,
    reason = "The launcher resolves a fixed versioned C ABI export."
)]
#[unsafe(no_mangle)]
pub extern "C" fn axlauncher_accounts_v1() -> i32 {
    run()
}

fn run() -> i32 {
    let account_worker = RefCell::new(None);
    serve(move |command: Command, reply, cancel| {
        let request = command.into_parts().map_err(|error| error.to_string());
        let worker = request.and_then(|(data, dns, action)| {
            for_root(&account_worker, data).map(|worker| (worker, dns, action))
        });
        async move {
            let (worker, dns, action) = worker?;
            worker.handle(dns, action, reply, cancel).await
        }
    })
}

type WorkerSlot = RefCell<Option<(PathBuf, Rc<Accounts<SystemCredentials>>)>>;

fn for_root(slot: &WorkerSlot, data: DataDir) -> Result<Rc<Accounts<SystemCredentials>>, String> {
    let root = data.path(DataPath::Root).to_path_buf();
    let mut slot = slot.borrow_mut();
    if let Some((existing, worker)) = &*slot {
        if *existing != root {
            return Err("The account worker belongs to a different data directory.".into());
        }
        return Ok(Rc::clone(worker));
    }
    let worker =
        Rc::new(Accounts::new(data, SystemCredentials).map_err(|error| error.to_string())?);
    *slot = Some((root, Rc::clone(&worker)));
    Ok(worker)
}

struct Accounts<Store> {
    service: AccountService<Store>,
    choices: RefCell<login::Choices>,
    /// The host's latest name-resolution choice for new sign-in clients.
    dns: Cell<DnsResolution>,
}

impl<Store: CredentialStore + 'static> Accounts<Store> {
    fn new(data: DataDir, store: Store) -> Result<Self, AccountError> {
        Ok(Self {
            service: AccountService::new(data, store)?,
            choices: RefCell::new(login::Choices::default()),
            dns: Cell::default(),
        })
    }

    async fn handle(
        self: Rc<Self>,
        dns: DnsResolution,
        action: Action,
        reply: Responder<Reply>,
        cancel: Cancellation,
    ) -> Result<(), String> {
        self.dns.set(dns);
        let commit = SignInCommit::reporting(cancel.clone(), move || reply.send(Reply::Saving));
        let outcome = self.dispatch(action, reply, &cancel, &commit).await;
        self.update_retention(reply.retention()).await;
        outcome
    }

    async fn dispatch(
        self: &Rc<Self>,
        action: Action,
        reply: Responder<Reply>,
        cancel: &Cancellation,
        commit: &SignInCommit,
    ) -> Result<(), String> {
        match action {
            Action::Change(change) => self.change(change, reply, cancel).await,
            Action::Microsoft {
                launcher,
                method,
                expected,
                proxy,
            } => {
                self.microsoft(
                    method,
                    login::Target::new(launcher, expected),
                    proxy,
                    reply,
                    commit,
                )
                .await
            }
            Action::Yggdrasil {
                launcher,
                url,
                username,
                password,
                expected,
            } => {
                self.third_party(
                    login::ThirdParty::SignIn {
                        url,
                        username,
                        password,
                        target: login::Target::new(launcher, expected),
                    },
                    reply,
                    commit,
                )
                .await
            }
            Action::Choose { choice, profile } => {
                self.third_party(
                    login::ThirdParty::Choose {
                        choice,
                        profile: profile.id(),
                    },
                    reply,
                    commit,
                )
                .await
            }
            Action::DiscardChoice(choice) => {
                self.choices.borrow_mut().remove(&choice);
                Ok(())
            }
            Action::Resolve { key, proxy } => self.resolve(key, proxy, reply, cancel).await,
        }
    }

    async fn change(
        &self,
        change: Change,
        reply: Responder<Reply>,
        cancel: &Cancellation,
    ) -> Result<(), String> {
        let writes = !matches!(change, Change::Read);
        if !cancel.is_pending() || (writes && !cancel.begin_commit()) {
            return reply.send(Reply::Cancelled);
        }
        if writes {
            reply.send(Reply::Saving)?;
        }
        let (committed, notice) = match self.apply(change).await {
            Ok((committed, notice)) => (committed, notice.map(str::to_owned)),
            Err(error) => (None, Some(error.to_string())),
        };
        if writes && committed.is_none() {
            reply.send(Reply::WriteUnchanged)?;
        }
        self.snapshot(|observation| reply.send(observation), notice, committed)
            .await
    }

    async fn apply(
        &self,
        change: Change,
    ) -> Result<(Option<AccountCommit>, Option<&'static str>), AccountError> {
        let committed = match change {
            Change::Read => None,
            Change::CreateLauncher { name } => {
                let launcher = self.service.create_launcher(&name)?;
                Some(AccountCommit::new(
                    CommittedChange::LauncherCreated(launcher),
                    Some(SelectionChange::Launcher {
                        launcher,
                        minecraft: None,
                    }),
                ))
            }
            Change::SelectLauncher(id) => self.service.select_launcher(id)?.map(|selection| {
                AccountCommit::new(CommittedChange::LauncherSelected(id), Some(selection))
            }),
            Change::AddOffline {
                launcher,
                name,
                uuid,
            } => {
                let key = self.service.add_offline(launcher, &name, Some(&uuid))?;
                Some(AccountCommit::new(
                    CommittedChange::OfflineAdded(key),
                    Some(SelectionChange::Minecraft {
                        launcher,
                        selected: Some(key.id()),
                    }),
                ))
            }
            Change::Select { launcher, id } => {
                self.service
                    .select(launcher, id)?
                    .then_some(AccountCommit::new(
                        CommittedChange::MinecraftSelected {
                            launcher,
                            selected: id,
                        },
                        Some(SelectionChange::Minecraft {
                            launcher,
                            selected: id,
                        }),
                    ))
            }
            Change::Remove(key) => {
                let (cleared, selection) = self.service.remove(key).await?;
                let notice = (!cleared).then_some(
                    "The account was removed. The launcher will retry clearing its system credential.",
                );
                let committed = AccountCommit::new(CommittedChange::Removed(key), selection);
                return Ok((Some(committed), notice));
            }
        };
        Ok((committed, None))
    }

    async fn snapshot(
        &self,
        mut send: impl FnMut(Reply) -> Result<(), String>,
        notice: Option<String>,
        committed: Option<AccountCommit>,
    ) -> Result<(), String> {
        if let Some(committed) = committed {
            send(Reply::Committed(committed))?;
        }
        let snapshot = self
            .service
            .snapshot()
            .await
            .map_err(|error| error.to_string())?;
        send(Reply::Snapshot { snapshot, notice })
    }

    async fn resolve(
        &self,
        key: AccountKey,
        proxy: Option<ServiceHost>,
        reply: Responder<Reply>,
        cancel: &Cancellation,
    ) -> Result<(), String> {
        if !key.id().is_online() {
            return reply.send(self.offline_reply(key, cancel)?);
        }
        let network = auth(self.dns.get(), proxy)?;
        reply.send(self.launch_reply(key, &network, cancel).await?)
    }

    fn offline_reply(&self, key: AccountKey, cancel: &Cancellation) -> Result<Reply, String> {
        if !cancel.begin_commit() {
            return Ok(Reply::Cancelled);
        }
        let name = self
            .service
            .offline_name(key)
            .map_err(|error| error.to_string())?;
        Ok(Reply::Identity(Identity::Offline { name }))
    }

    async fn launch_reply(
        &self,
        key: AccountKey,
        network: &impl AuthNetwork,
        cancel: &Cancellation,
    ) -> Result<Reply, String> {
        let identity = tokio::select! {
            biased;
            () = cancel.cancelled() => return Ok(Reply::Cancelled),
            result = self.launch_identity(key, network) => result?,
        };
        Ok(if cancel.begin_commit() {
            Reply::Identity(identity)
        } else {
            Reply::Cancelled
        })
    }

    async fn launch_identity(
        &self,
        key: AccountKey,
        network: &impl AuthNetwork,
    ) -> Result<Identity, String> {
        let identity = self
            .service
            .resolve(key, network)
            .await
            .map_err(|error| error.to_string())?;
        Ok(match identity {
            LaunchIdentity::Microsoft {
                account,
                access_token,
                xuid,
            } => Identity::Microsoft {
                name: account.name().to_owned(),
                access_token,
                xuid,
            },
            LaunchIdentity::Yggdrasil {
                account,
                access_token,
            } => {
                let server = account
                    .server()
                    .ok_or("The third-party account is missing its server.")?;
                let metadata = yggdrasil::launch_metadata(network, server)
                    .await
                    .map_err(|error| error.to_string())?;
                Identity::Yggdrasil {
                    name: account.name().to_owned(),
                    access_token,
                    url: server.url().to_owned(),
                    metadata: STANDARD.encode(metadata),
                }
            }
        })
    }

    async fn update_retention(&self, retention: axlauncher_worker::Retention<Reply>) {
        let volatile = self.service.has_volatile_session().await;
        retention.set(volatile || !self.choices.borrow().is_empty());
    }
}

fn auth(dns: DnsResolution, proxy: Option<ServiceHost>) -> Result<AuthHttp, String> {
    AuthHttp::desktop(dns)
        .map(|network| network.with_fallen_proxy(proxy))
        .map_err(|_| "Could not initialize online sign-in.".to_owned())
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/accounts/src/worker.rs"]
mod tests;
