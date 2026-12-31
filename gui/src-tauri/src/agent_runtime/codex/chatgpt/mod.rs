//! One application-owned ChatGPT account, connected with Sign in with ChatGPT.
//!
//! Pipeline signs in as its own registered app and asks to use the person's
//! plan; no Codex process signs in or holds a login. Each one reads a one-hour
//! access token through a credential command (`provider.rs`), so renewing it
//! needs no restart and no token enters an environment the model's commands
//! inherit. `account.lock` stops a second Pipeline process from owning the
//! account, because a refresh token works once. The app and the command line
//! each say what holds it.
//!
//! A call holds a read lease for its whole life, including uncertain-outcome
//! cleanup; sign-in, sign-out and account choice take the write lease. Reviews
//! and automations wait for a sign-in someone left open in the browser; a
//! message someone just sent says what to do about it. When the
//! account changes, every Codex process is closed: it may still hold a token it
//! read minutes earlier.
//!
//! Renewal runs as its own task. A caller that gives up must not abandon a
//! refresh whose answer carries the only usable token.

mod available;
mod callback;
mod commands;
mod identity;
mod models;
mod oauth;
pub(crate) mod provider;
mod retire;
mod store;
#[cfg(test)]
mod test_service;
#[cfg(test)]
mod tests;
pub(crate) mod web;

use super::{AccountState, AccountStatus, AppServerClient, LoginStart, ModelCatalog};
use crate::review_run::ReviewRun as _;
use crate::safety::private_directory;
pub(crate) use available::plan_ready;
use callback::{Listener, Reply};
pub(crate) use commands::*;
pub(crate) use oauth::UNREACHABLE;
use oauth::{Attempt, Authorize, Failure, Service};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use store::{Record, Registration, Session, Store};
use tokio::sync::{oneshot, watch, Mutex, OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

static ACCOUNT: OnceLock<Mutex<Option<Arc<ChatgptAccount>>>> = OnceLock::new();
const BUSY: &str = "Wait for active Conversations, Reviews, or the current sign-in to finish before changing the ChatGPT account";
const SIGN_IN_WAITING: &str = "A ChatGPT sign-in is waiting in your browser. Finish it, or cancel it in Settings → Models → ChatGPT.";
pub(crate) const ACCOUNT_IN_USE: &str =
    "Another Pipeline process is using ChatGPT, such as a review started in Terminal. Try again when it finishes.";
/// What the command line says instead. The app holds the account until it quits.
const ACCOUNT_IN_USE_BY_APP: &str = "The Pipeline app or another command is using ChatGPT. Quit the app, or wait for the other command to finish, then try again.";
static COMMAND_LINE: AtomicBool = AtomicBool::new(false);
const SIGN_IN: &str = "Sign in to ChatGPT in Settings to use Conversations and Reviews";
const PLAN_OFF: &str =
    "Pipeline can't use your ChatGPT plan yet. Turn on plan use in Settings → Models → ChatGPT";
const AUTOMATIONS_OFF: &str = "Automations can't use your ChatGPT plan yet. In Settings → Models → ChatGPT, open More account actions and choose Allow automations, then retry";
/// `unsupported_account_type` for a sign-in without permission to use the plan.
const PLAN_OFF_KIND: &str = "plan_use_off";
/// How long someone has to finish in the browser.
const SIGN_IN_LIMIT: Duration = Duration::from_secs(600);
/// Codex keeps a token for up to five minutes, so one with ten minutes left at
/// the start of a request can't run out before the next reading.
const FRESH: i64 = 600;
/// While work is running, renew this long before the token expires.
const RENEW_LEFT: i64 = 900;
/// An unused sign-in ends after 30 days. Renewing weekly keeps it.
const RENEW_IDLE: i64 = 7 * 24 * 3600;
const KEEPER_TICK: Duration = Duration::from_secs(30);

pub(crate) struct ChatgptAccount {
    service: Service,
    store: Store,
    root: PathBuf,
    user_home: PathBuf,
    record: StdMutex<Record>,
    activity: Arc<RwLock<()>>,
    /// One renewal, sign-in or sign-out changes the tokens at a time.
    serial: Mutex<()>,
    /// Held while the record is saved. True when this computer doesn't hold
    /// what `record` does yet, so the next tick tries again.
    unsaved: StdMutex<bool>,
    clients: StdMutex<Vec<AppServerClient>>,
    pending: StdMutex<Option<PendingLogin>>,
    /// What is wrong with the account, until a sign-in or renewal works.
    problem: StdMutex<Option<String>>,
    /// Why the last sign-in failed. The account in use may be fine.
    sign_in_error: StdMutex<Option<String>>,
    catalog: Mutex<Option<(String, Instant, ModelCatalog)>>,
    /// Changes with the account, so a page never applies an old account's data.
    epoch: AtomicU64,
    events: tokio::sync::broadcast::Sender<()>,
    _lock: std::fs::File,
}

struct PendingLogin {
    id: String,
    epoch: u64,
    cancel: oneshot::Sender<()>,
}

/// Which account a sign-in is for.
#[derive(Clone, Copy)]
pub(crate) enum Choice<'a> {
    /// The account used last, or a new one if there is none.
    Last,
    Another,
    Saved(&'a str),
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountLogin {
    pub login_id: String,
    pub epoch: u64,
}

/// A sign-in waiting for the browser.
pub(crate) struct BrowserLogin {
    pub start: LoginStart,
    /// The address on this computer that leads to the sign-in page.
    pub address: String,
    /// Turns true when the browser comes for the page, and closes when the
    /// sign-in ends.
    pub arrived: watch::Receiver<bool>,
}

/// An account that can be signed in to again without a new registration.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExistingAccount {
    pub source: String,
    pub label: String,
    pub email: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    pub account: AccountState,
    pub epoch: u64,
    /// The installed Codex version, or nothing when Codex can't be used.
    pub version: String,
    pub login_in_progress: bool,
    pub pending_login: Option<AccountLogin>,
    pub existing_accounts: Vec<ExistingAccount>,
    /// An earlier version's sign-in is still here and can't be used.
    pub sign_in_again: bool,
    /// The first-use notes this account has seen.
    pub seen: Vec<String>,
    pub error: Option<String>,
    /// Why the last sign-in failed, which says nothing about the account in use.
    pub sign_in_error: Option<String>,
}

fn locked<T>(mutex: &StdMutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// This process is `pipeline-cli`, so its messages speak to Terminal.
pub(crate) fn run_from_command_line() {
    COMMAND_LINE.store(true, Ordering::Relaxed);
}

fn in_use(command_line: bool) -> &'static str {
    if command_line {
        ACCOUNT_IN_USE_BY_APP
    } else {
        ACCOUNT_IN_USE
    }
}

pub(crate) async fn connect() -> Result<Arc<ChatgptAccount>, String> {
    let mut slot = ACCOUNT.get_or_init(|| Mutex::new(None)).lock().await;
    if let Some(account) = slot.as_ref() {
        return Ok(account.clone());
    }
    let user_home = crate::home::dir().ok_or("Cannot determine the user home")?;
    let root = account_root(&user_home);
    let account = tokio::task::spawn_blocking(move || {
        let store = Store::open(&root)?;
        ChatgptAccount::open(root, user_home, Service::openai()?, store)
    })
    .await
    .map_err(|error| error.to_string())??;
    account.keep_fresh();
    *slot = Some(account.clone());
    Ok(account)
}

fn account_root(user_home: &Path) -> PathBuf {
    user_home.join(".pipeline/providers/chatgpt")
}

/// The Codex settings that connect a runtime to this account: a line for the
/// top of `config.toml` and tables for its end.
pub(crate) fn provider_config() -> Result<(String, String), String> {
    // A program that forgets to answer would start Codex here, which would
    // start that program again, without end.
    if provider::token_requested() {
        return Err("This program can't give Codex the ChatGPT token".into());
    }
    let user_home = crate::home::dir().ok_or("Cannot determine the user home")?;
    let program = std::env::current_exe()
        .map_err(|error| format!("Could not locate Pipeline's own program: {error}"))?;
    let access = account_root(&user_home).join("runtime").join("access.json");
    Ok((
        provider::selection(),
        provider::tables(Service::API, &program, &access)?,
    ))
}

impl ChatgptAccount {
    fn open(
        root: PathBuf,
        user_home: PathBuf,
        service: Service,
        store: Store,
    ) -> Result<Arc<Self>, String> {
        private_directory(&root)?;
        let mut options = std::fs::OpenOptions::new();
        options.create(true).read(true).write(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let lock = options
            .open(root.join("account.lock"))
            .map_err(|_| "Cannot open ChatGPT account lock")?;
        lock.try_lock()
            .map_err(|_| in_use(COMMAND_LINE.load(Ordering::Relaxed)))?;
        // A sign-in that can't be read asks for a new one; it stops nothing else.
        let (record, problem) = match store.read() {
            Ok(record) => (record, None),
            Err(error) => (Record::default(), Some(error)),
        };
        let current = record
            .session
            .as_ref()
            .filter(|session| session.expires_at > now());
        store.publish(current)?;
        Ok(Arc::new(Self {
            service,
            store,
            root,
            user_home,
            record: StdMutex::new(record),
            activity: Arc::new(RwLock::new(())),
            serial: Mutex::new(()),
            unsaved: StdMutex::new(false),
            clients: StdMutex::new(Vec::new()),
            pending: StdMutex::new(None),
            problem: StdMutex::new(problem),
            sign_in_error: StdMutex::new(None),
            catalog: Mutex::new(None),
            epoch: AtomicU64::new(1),
            events: tokio::sync::broadcast::channel(16).0,
            _lock: lock,
        }))
    }

    fn session(&self) -> Option<Session> {
        locked(&self.record).session.clone()
    }

    fn announce(&self) {
        let _ = self.events.send(());
    }

    /// Saves the account as it is now and hands its token to Codex. Both are
    /// tried, so a failed save doesn't leave Codex with a spent token, and both
    /// are tried again later if either fails.
    fn save(&self) -> Result<(), String> {
        let mut unsaved = locked(&self.unsaved);
        let record = locked(&self.record).clone();
        let saved = self.store.write(&record);
        let published = self.store.publish(record.session.as_ref());
        *unsaved = saved.is_err() || published.is_err();
        saved.and(published)
    }

    /// Why the account can't be used or changed at this moment.
    fn busy(&self) -> &'static str {
        if locked(&self.pending).is_some() {
            SIGN_IN_WAITING
        } else {
            BUSY
        }
    }

    /// Keeps the account in use as it is. A sign-in that works closes every
    /// runtime, so whoever may have waited for one starts or checks its runtime
    /// while holding this. The error says why it can't be held now; an
    /// automation has nobody to tell, so it waits.
    pub async fn hold(&self) -> Result<OwnedRwLockReadGuard<()>, String> {
        if automated() {
            return Ok(self.activity.clone().read_owned().await);
        }
        self.activity
            .clone()
            .try_read_owned()
            .map_err(|_| self.busy().into())
    }

    /// A review's connection, and the hold that keeps it open. It waits for a
    /// sign-in in the browser first, up to the call's own time limit: a refused
    /// call ends the step, and so does a connection the sign-in closes.
    pub async fn connect_when_free<T>(
        &self,
        connect: impl std::future::Future<Output = Result<T, String>>,
    ) -> Result<(T, OwnedRwLockReadGuard<()>), String> {
        let held = self.activity.clone().read_owned().await;
        Ok((connect.await?, held))
    }

    pub async fn status(self: &Arc<Self>, refresh: bool) -> Result<Status, String> {
        if refresh {
            let _lease = self.hold().await?;
            if self.session().is_some() {
                self.renew().await?;
            }
        }
        let record = locked(&self.record).clone();
        let session = record.session.as_ref();
        let plan = session.is_some_and(Session::plan);
        let account = AccountState {
            status: match (session, plan) {
                (None, _) => AccountStatus::SignedOut,
                (Some(_), true) => AccountStatus::Chatgpt,
                (Some(_), false) => AccountStatus::Unsupported,
            },
            email: session.and_then(|session| session.registration.email.clone()),
            plan_type: None,
            unsupported_account_type: (session.is_some() && !plan).then(|| PLAN_OFF_KIND.into()),
            requires_openai_auth: true,
        };
        let pending_login = locked(&self.pending).as_ref().map(|pending| AccountLogin {
            login_id: pending.id.clone(),
            epoch: pending.epoch,
        });
        let (version, codex) = match super::session::installed_version().await {
            Ok(version) => (version, None),
            Err(error) => (String::new(), Some(error)),
        };
        let (root, user_home) = (self.root.clone(), self.user_home.clone());
        let sign_in_again = session.is_none()
            && tokio::task::spawn_blocking(move || retire::waiting(&root, &user_home))
                .await
                .unwrap_or(false);
        let problem = locked(&self.problem).clone();
        let sign_in_error = locked(&self.sign_in_error).clone();
        Ok(Status {
            account,
            epoch: self.epoch.load(Ordering::Acquire),
            version,
            login_in_progress: pending_login.is_some(),
            pending_login,
            existing_accounts: others(&record),
            sign_in_again,
            seen: record.seen,
            error: problem.or(codex),
            sign_in_error,
        })
    }

    /// Read leases span complete native work, including owner-specific cleanup.
    pub async fn lease(
        self: &Arc<Self>,
        client: &AppServerClient,
    ) -> Result<OwnedRwLockReadGuard<()>, String> {
        let permit = self.hold().await?;
        self.ready().await?;
        // OpenAI asks for express consent before an app uses the plan while
        // the person is away.
        if automated()
            && !locked(&self.record)
                .seen
                .iter()
                .any(|note| note == "automations")
        {
            return Err(AUTOMATIONS_OFF.into());
        }
        self.register(client);
        Ok(permit)
    }

    /// Register an idle execution runtime. Signed-out startup is valid.
    pub async fn attach(self: &Arc<Self>, client: &AppServerClient) {
        self.register(client);
        if self.session().is_some() {
            // Its first lease reports a sign-in that needs attention.
            let _ = self.ready().await;
        }
    }

    fn register(&self, client: &AppServerClient) {
        let mut clients = locked(&self.clients);
        clients.retain(|known| !known.is_closed());
        if !clients.iter().any(|known| known.same_connection(client)) {
            clients.push(client.clone());
        }
    }

    /// A signed-in account that lets Pipeline use its plan, with a token that
    /// outlasts Codex's own copy of it.
    async fn ready(self: &Arc<Self>) -> Result<(), String> {
        let session = self.session().ok_or(SIGN_IN)?;
        if !session.plan() {
            return Err(PLAN_OFF.into());
        }
        if session.expires_at - now() > FRESH {
            return Ok(());
        }
        match self.renew().await {
            // An outage right now needn't stop work the current token can do.
            Err(_)
                if self
                    .session()
                    .is_some_and(|session| session.expires_at - now() > 60) =>
            {
                Ok(())
            }
            result => result,
        }
    }

    /// Replaces the access token and the refresh token that bought it.
    async fn renew(self: &Arc<Self>) -> Result<(), String> {
        let account = self.clone();
        tokio::spawn(async move { account.renew_once().await })
            .await
            .map_err(|_| Failure::Unavailable.to_string())?
    }

    async fn renew_once(&self) -> Result<(), String> {
        let asked = now();
        let _serial = self.serial.lock().await;
        let session = self.session().ok_or(SIGN_IN)?;
        // Someone else renewed while this call waited its turn.
        if session.renewed_at >= asked && session.expires_at - now() > FRESH {
            return Ok(());
        }
        let client_id = &session.registration.client_id;
        match self.service.refresh(client_id, &session.refresh).await {
            Ok(tokens) => {
                let same = tokens.id_token.as_deref().is_none_or(|token| {
                    identity::refreshed(token)
                        .is_some_and(|found| found.subject == session.registration.subject)
                });
                if !same {
                    return Err(self.end(Failure::Invalid));
                }
                // The old refresh token is spent, so the new ones are kept in
                // memory even if this computer can't save them.
                if let Some(current) = locked(&self.record).session.as_mut() {
                    current.renew(tokens, now());
                }
                self.save()?;
                let healed = locked(&self.problem).take().is_some();
                if locked(&self.sign_in_error).take().is_some() || healed {
                    self.announce();
                }
                Ok(())
            }
            Err(Failure::Ended) => Err(self.end(Failure::Ended)),
            Err(failure) => Err(failure.to_string()),
        }
    }

    /// Forgets a sign-in OpenAI no longer accepts. Its registration stays, so
    /// signing in again takes one step.
    fn end(&self, failure: Failure) -> String {
        let message = failure.to_string();
        locked(&self.record).session = None;
        let _ = self.save();
        *locked(&self.problem) = Some(message.clone());
        self.announce();
        message
    }

    /// Renews ahead of time while work is running, and weekly while idle.
    fn keep_fresh(self: &Arc<Self>) {
        let account = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(KEEPER_TICK).await;
                let Some(account) = account.upgrade() else {
                    return;
                };
                account.keep().await;
            }
        });
    }

    /// One tick: retries a save that failed, and renews when it is time.
    async fn keep(self: &Arc<Self>) {
        let unsaved = *locked(&self.unsaved);
        if unsaved {
            let _ = self.save();
        }
        if self.renewal_due() {
            let _ = self.renew().await;
        }
    }

    fn renewal_due(&self) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        let working = self.activity.try_write().is_err();
        let (time, left) = (now(), session.expires_at - now());
        (working && left <= RENEW_LEFT && (time >= session.renew_from || left <= FRESH))
            || time - session.renewed_at >= RENEW_IDLE
    }

    /// Stops every Codex process from using a token it read earlier.
    async fn close_runtimes(&self) {
        let clients = std::mem::take(&mut *locked(&self.clients));
        for client in clients.iter().filter(|client| !client.is_closed()) {
            let _ = client.close_writer().await;
            client.fail("ChatGPT account changed; reconnect this runtime", false);
        }
    }

    pub async fn begin_login(
        self: &Arc<Self>,
        choice: Choice<'_>,
    ) -> Result<(AccountLogin, BrowserLogin), String> {
        let permit = self
            .activity
            .clone()
            .try_write_owned()
            .map_err(|_| self.busy())?;
        let (known, consent) = {
            let record = locked(&self.record);
            let known = match choice {
                Choice::Last => record.registrations.first().cloned(),
                Choice::Another => None,
                Choice::Saved(source) => Some(
                    record
                        .registration(source)
                        .cloned()
                        .ok_or("That saved ChatGPT account is no longer available")?,
                ),
            };
            // Approving again is only needed where plan use was left off.
            let consent = record.session.as_ref().is_some_and(|session| {
                !session.plan() && Some(&session.registration) == known.as_ref()
            });
            (known, consent)
        };
        let endpoints = self.service.endpoints().await.map_err(|e| e.to_string())?;
        let listener = Listener::open().await?;
        let attempt = Attempt::new()?;
        let redirect = listener.address();
        let auth_url = endpoints.authorize(
            &self.service,
            &attempt,
            &Authorize {
                client_id: known.as_ref().map(|known| known.client_id.as_str()),
                email: known.as_ref().and_then(|known| known.email.as_deref()),
                host_id: &self.store.host()?,
                redirect: &redirect,
                consent,
            },
        )?;
        let (cancel, canceled) = oneshot::channel();
        let (arriving, arrived) = watch::channel(false);
        let login = AccountLogin {
            // Names this attempt to the page; the state stays private.
            login_id: Attempt::new()?.nonce,
            epoch: self.epoch.load(Ordering::Acquire),
        };
        *locked(&self.pending) = Some(PendingLogin {
            id: login.login_id.clone(),
            epoch: login.epoch,
            cancel,
        });
        *locked(&self.problem) = None;
        *locked(&self.sign_in_error) = None;
        self.announce();
        let browser = BrowserLogin {
            start: LoginStart {
                login_id: login.login_id.clone(),
                auth_url: auth_url.clone(),
            },
            address: listener.start_address(),
            arrived,
        };
        let account = self.clone();
        tokio::spawn(async move {
            let reply = listener.reply(&auth_url, &attempt.state, &arriving);
            let reply = tokio::select! {
                _ = canceled => None,
                reply = tokio::time::timeout(SIGN_IN_LIMIT, reply) => Some(reply),
            };
            drop(arriving);
            let result = match reply {
                None => Ok(()),
                Some(Err(_)) => Err("ChatGPT sign-in timed out. Try again.".to_string()),
                Some(Ok(Reply::Refused(code))) => Err(refused(code.as_deref())),
                Some(Ok(Reply::Code { code, client_id })) => {
                    account
                        .complete(&endpoints, known, &code, client_id, &attempt, &redirect)
                        .await
                }
            };
            if let Err(error) = result {
                *locked(&account.sign_in_error) = Some(error);
            }
            account.settle(permit);
        });
        Ok((login, browser))
    }

    /// Ends the sign-in's hold on the account and tells every page.
    fn settle(&self, permit: OwnedRwLockWriteGuard<()>) {
        locked(&self.pending).take();
        drop(permit);
        self.announce();
    }

    /// Turns the browser's one-time code into a saved sign-in.
    async fn complete(
        self: &Arc<Self>,
        endpoints: &oauth::Endpoints,
        known: Option<Registration>,
        code: &str,
        client_id: Option<String>,
        attempt: &Attempt,
        redirect: &str,
    ) -> Result<(), String> {
        const UNREGISTERED: &str = "ChatGPT didn't finish connecting Pipeline. Try again.";
        let client_id = match (known.as_ref(), client_id) {
            (Some(known), None) => known.client_id.clone(),
            (Some(known), Some(given)) if given == known.client_id => given,
            (None, Some(given)) if oauth::issued(&given) => given,
            _ => return Err(UNREGISTERED.into()),
        };
        let tokens = self
            .service
            .exchange(endpoints, &client_id, code, &attempt.verifier, redirect)
            .await
            .map_err(|failure| match failure {
                // A code that no longer works isn't a sign-in that ended.
                Failure::Ended => UNREGISTERED.to_string(),
                failure => failure.to_string(),
            })?;
        let id_token = tokens.id_token.as_deref().ok_or(UNREGISTERED)?;
        let identity = identity::verify(
            &self.service,
            endpoints,
            id_token,
            &client_id,
            &attempt.nonce,
        )
        .await
        .map_err(|failure| failure.to_string())?;
        if known.is_some_and(|known| known.subject != identity.subject) {
            return Err("You signed in to a different ChatGPT account. To add it, choose Use another account.".into());
        }
        let registration = Registration {
            client_id,
            subject: identity.subject,
            email: identity.email,
        };
        // A renewal under way belongs to the account being replaced. Its answer
        // must land first, or this account would end up with that one's token.
        let serial = self.serial.lock().await;
        let previous = self.session();
        {
            // Nothing changes unless this computer can keep the new sign-in.
            let mut unsaved = locked(&self.unsaved);
            let mut record = locked(&self.record).clone();
            record.sign_in(Session::new(registration.clone(), tokens, now()));
            let kept = self
                .store
                .write(&record)
                .and_then(|()| self.store.publish(record.session.as_ref()));
            if let Err(error) = kept {
                drop(unsaved);
                // Part of the new sign-in may be on disk already.
                let _ = self.save();
                return Err(error);
            }
            *locked(&self.record) = record;
            *unsaved = false;
        }
        drop(serial);
        *locked(&self.problem) = None;
        self.epoch.fetch_add(1, Ordering::AcqRel);
        *self.catalog.lock().await = None;
        self.close_runtimes().await;
        if let Some(previous) =
            previous.filter(|old| old.registration.client_id != registration.client_id)
        {
            // Its tokens were just discarded, so nothing could end it later.
            let _ = self
                .service
                .revoke(&previous.registration.client_id, &previous.refresh)
                .await;
        }
        retire::finish(&self.root, &self.user_home).await
    }

    pub async fn cancel_login(&self, id: &str, epoch: Option<u64>) -> Result<bool, String> {
        let mut pending = locked(&self.pending);
        let matches = pending
            .as_ref()
            .is_some_and(|pending| pending.id == id && epoch.is_none_or(|e| e == pending.epoch));
        if !matches {
            return Err("This sign-in is no longer active; refresh the ChatGPT account".into());
        }
        // The waiting task ends the attempt; once it has a code it finishes.
        Ok(pending
            .take()
            .is_some_and(|pending| pending.cancel.send(()).is_ok()))
    }

    pub async fn logout(&self) -> Result<(), String> {
        let _permit = self.activity.try_write().map_err(|_| self.busy())?;
        let _serial = self.serial.lock().await;
        let session = self.session();
        let ended = match &session {
            Some(session) => {
                self.service
                    .revoke(&session.registration.client_id, &session.refresh)
                    .await
            }
            None => Ok(()),
        };
        {
            let mut record = locked(&self.record);
            record.session = None;
            // Signing out also takes back the permission to use the plan while
            // the person is away. A sign-in that merely ended keeps it.
            record.seen.retain(|note| note != "automations");
        }
        let saved = self.save();
        *locked(&self.problem) = None;
        *locked(&self.sign_in_error) = None;
        self.epoch.fetch_add(1, Ordering::AcqRel);
        *self.catalog.lock().await = None;
        self.close_runtimes().await;
        self.announce();
        saved?;
        let retired = retire::finish(&self.root, &self.user_home).await;
        ended.map_err(|_| "Signed out on this computer, but ChatGPT didn't confirm it. To be sure, open Settings → Security and login → Sign in with ChatGPT in ChatGPT and disconnect Pipeline.".to_string())?;
        retired
    }

    /// The plan's models. A list already read stands in during an outage, and
    /// while a sign-in is open: the account in use stays until that one works.
    pub async fn models(self: &Arc<Self>) -> Result<ModelCatalog, String> {
        let _lease = match self.hold().await {
            Ok(lease) => lease,
            Err(busy) => {
                let session = self.session().ok_or(SIGN_IN)?;
                let cached = self.catalog.lock().await;
                return cached
                    .as_ref()
                    .filter(|(subject, _, _)| *subject == session.registration.subject)
                    .map(|(_, _, catalog)| catalog.clone())
                    .ok_or(busy);
            }
        };
        self.ready().await?;
        let session = self.session().ok_or(SIGN_IN)?;
        let mut cached = self.catalog.lock().await;
        let known = cached
            .as_ref()
            .filter(|(subject, _, _)| *subject == session.registration.subject);
        if let Some((_, _, catalog)) = known.filter(|(_, read, _)| read.elapsed() < models::FRESH) {
            return Ok(catalog.clone());
        }
        match models::read(&self.service, &session.access).await {
            Ok(catalog) => {
                *cached = Some((
                    session.registration.subject,
                    Instant::now(),
                    catalog.clone(),
                ));
                Ok(catalog)
            }
            Err(error) => known.map(|(_, _, catalog)| catalog.clone()).ok_or(error),
        }
    }

    /// Records that this account has seen a first-use note.
    pub fn note_seen(&self, note: &str) -> Result<(), String> {
        const NOTES: [&str; 2] = ["welcome", "automations"];
        if !NOTES.contains(&note) {
            return Err("Unknown note".into());
        }
        {
            let mut record = locked(&self.record);
            if record.session.is_none() || record.seen.iter().any(|seen| seen == note) {
                return Ok(());
            }
            record.seen.push(note.into());
        }
        self.save()?;
        self.announce();
        Ok(())
    }
}

/// What to say when the browser came back without a sign-in. `code` is the
/// reason OpenAI gave, as one of its fixed words.
fn refused(code: Option<&str>) -> String {
    match code {
        Some("access_denied") => "ChatGPT sign-in was cancelled in the browser.".into(),
        Some(code) => format!("ChatGPT couldn't finish the sign-in ({code}). Try again, or ask your workspace administrator if it keeps happening."),
        None => "ChatGPT couldn't finish the sign-in. Try again.".into(),
    }
}

/// Whether an automation started this work. Its conversation turns and its
/// reviews both carry the automation's allowance.
fn automated() -> bool {
    crate::usage_allowance::current().is_some()
        || crate::run_scope::current()
            .review()
            .allowance
            .get()
            .is_some()
}

/// Saved accounts other than the one in use.
fn others(record: &Record) -> Vec<ExistingAccount> {
    let current = record
        .session
        .as_ref()
        .map(|session| session.registration.client_id.as_str());
    record
        .registrations
        .iter()
        // Signed out, the main button already offers the last account.
        .skip(usize::from(current.is_none()))
        .filter(|known| Some(known.client_id.as_str()) != current)
        .map(|known| ExistingAccount {
            source: known.client_id.clone(),
            label: known.email.clone().unwrap_or_else(|| "ChatGPT".into()),
            email: known.email.clone(),
        })
        .collect()
}

pub(crate) async fn shutdown() {
    let Some(slot) = ACCOUNT.get() else { return };
    let Some(account) = slot.lock().await.take() else {
        return;
    };
    // A renewal under way holds the only usable refresh token.
    let _ = tokio::time::timeout(Duration::from_secs(5), account.serial.lock()).await;
    let unsaved = *locked(&account.unsaved);
    if unsaved {
        let _ = account.save();
    }
    let _ = account.store.publish(None);
}
