use super::test_service::{self, PLAN_SCOPES};
use super::*;

struct Fixture {
    temp: tempfile::TempDir,
    service: test_service::Service,
    account: Arc<ChatgptAccount>,
}

async fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let service = test_service::start().await;
    let account = open(&temp, &service);
    Fixture {
        temp,
        service,
        account,
    }
}

fn open(temp: &tempfile::TempDir, service: &test_service::Service) -> Arc<ChatgptAccount> {
    let root = temp.path().join("chatgpt");
    // A program that another test is starting holds a copy of the account's lock
    // for a moment, so one that was just let go may need another try.
    for _ in 0..200 {
        let opened = ChatgptAccount::open(
            root.clone(),
            temp.path().to_path_buf(),
            Service::at(&service.address, &format!("{}/v1", service.address)).unwrap(),
            Store::with_key(&root, || Ok([3; 32])).unwrap(),
        );
        match opened {
            Err(error) if error == ACCOUNT_IN_USE => {
                std::thread::sleep(Duration::from_millis(10));
            }
            opened => return opened.unwrap(),
        }
    }
    panic!("the account stayed in use")
}

/// The page's own query, as a browser would receive it.
fn page(login: &BrowserLogin) -> std::collections::HashMap<String, String> {
    reqwest::Url::parse(&login.start.auth_url)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

impl Fixture {
    /// Follows the redirect a browser would, with `reply` as its fields.
    async fn browser(&self, page: &std::collections::HashMap<String, String>, reply: &str) -> u16 {
        let address = format!("{}?{reply}&state={}", page["redirect_uri"], page["state"]);
        crate::http_client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(address)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    /// Starts a sign-in and finishes it in the "browser".
    async fn sign_in(&self, choice: Choice<'_>, reply: &str) {
        let (_, login) = self.account.begin_login(choice).await.unwrap();
        let page = page(&login);
        self.service.behavior.lock().unwrap().nonce = Some(page["nonce"].clone());
        assert_eq!(self.browser(&page, reply).await, 200);
        self.settled().await;
    }

    async fn settled(&self) {
        tokio::time::timeout(Duration::from_secs(10), async {
            while locked(&self.account.pending).is_some()
                || self.account.activity.try_write().is_err()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    fn requests(&self, path: &str) -> Vec<std::collections::HashMap<String, String>> {
        let seen = self.service.seen.lock().unwrap();
        seen.iter()
            .filter(|(found, _)| found == path)
            .map(|(_, form)| form.clone())
            .collect()
    }

    fn token(&self) -> Option<String> {
        store::read_access(&self.account.store.access()).map(|access| access.token)
    }

    fn set_expiry(&self, left: i64) {
        let mut record = locked(&self.account.record);
        let session = record.session.as_mut().unwrap();
        session.expires_at = now() + left;
        session.renewed_at = now() - 3600;
    }

    async fn status(&self) -> Status {
        self.account.status(false).await.unwrap()
    }
}

fn client() -> (AppServerClient, tokio::io::DuplexStream) {
    let (ours, theirs) = tokio::io::duplex(4096);
    let (read, write) = tokio::io::split(ours);
    (AppServerClient::from_io(1, read, write), theirs)
}

#[test]
fn an_outage_is_told_from_a_sign_in_that_needs_attention() {
    use crate::agent_runtime::codex::{RequestError, CHATGPT_UNREACHABLE};
    let code = |message: String| RequestError::account(message).code;
    assert_eq!(code(Failure::Unavailable.to_string()), CHATGPT_UNREACHABLE);
    for lasting in [SIGN_IN, PLAN_OFF, AUTOMATIONS_OFF] {
        assert_eq!(code(lasting.into()), "app_server_unavailable");
    }
}

#[tokio::test]
async fn a_first_sign_in_registers_and_hands_out_only_the_access_token() {
    let fixture = fixture().await;
    let (runtime, _server) = client();
    assert_eq!(
        fixture.account.lease(&runtime).await.unwrap_err(),
        SIGN_IN,
        "nothing runs before sign-in"
    );
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let status = fixture.status().await;
    assert_eq!(status.account.status, AccountStatus::Chatgpt);
    assert_eq!(
        status.account.email.as_deref(),
        Some("alice@example.invalid")
    );
    let exchange = &fixture.requests("/token")[0];
    assert_eq!(exchange["client_id"], "oaiapp_1");
    assert!(!exchange["code_verifier"].is_empty());
    assert!(fixture.token().unwrap().starts_with("access-"));
    let _lease = fixture.account.lease(&runtime).await.unwrap();
    assert_eq!(
        fixture.account.models().await.unwrap().models[0].model,
        "fixture"
    );
}

#[tokio::test]
async fn an_unfinished_or_mismatched_sign_in_changes_nothing() {
    let fixture = fixture().await;
    let (login, page_start) = fixture.account.begin_login(Choice::Last).await.unwrap();
    // One sign-in at a time, and only its own page can cancel it.
    assert!(fixture.account.begin_login(Choice::Last).await.is_err());
    assert!(fixture.account.logout().await.is_err());
    assert!(fixture
        .account
        .cancel_login("another", Some(login.epoch))
        .await
        .is_err());
    // A reply without the state is refused and doesn't use up the attempt.
    let mut wrong = page(&page_start);
    wrong.insert("state".into(), "wrong".into());
    assert_eq!(fixture.browser(&wrong, "code=x&client_id=y").await, 400);
    assert!(fixture.status().await.login_in_progress);
    assert!(fixture
        .account
        .cancel_login(&login.login_id, Some(login.epoch))
        .await
        .unwrap());
    fixture.settled().await;
    assert!(fixture
        .status()
        .await
        .error
        .is_none_or(|e| !e.contains("sign-in")));

    fixture.sign_in(Choice::Last, "error=access_denied").await;
    let failed = || async { fixture.status().await.sign_in_error.unwrap() };
    assert!(failed().await.contains("cancelled"));
    fixture.sign_in(Choice::Last, "error=server_error").await;
    let error = failed().await;
    assert!(error.contains("server_error") && !error.contains("cancelled"));

    // A token for another sign-in's nonce is not proof of this one.
    let (_, login) = fixture.account.begin_login(Choice::Last).await.unwrap();
    fixture.service.behavior.lock().unwrap().nonce = Some("another".into());
    fixture
        .browser(&page(&login), "code=x&client_id=oaiapp_1")
        .await;
    fixture.settled().await;
    let status = fixture.status().await;
    assert_eq!(status.account.status, AccountStatus::SignedOut);
    assert!(status.sign_in_error.is_some());
    assert!(fixture.token().is_none());
}

#[tokio::test]
async fn declining_plan_use_signs_in_without_letting_work_start() {
    let fixture = fixture().await;
    fixture.service.behavior.lock().unwrap().scope = "openid profile email offline_access".into();
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let status = fixture.status().await;
    assert_eq!(status.account.status, AccountStatus::Unsupported);
    assert_eq!(
        status.account.unsupported_account_type.as_deref(),
        Some(PLAN_OFF_KIND)
    );
    assert!(fixture.token().is_none());
    let (runtime, _server) = client();
    assert_eq!(fixture.account.lease(&runtime).await.unwrap_err(), PLAN_OFF);
    // Turning it on asks for approval again, for the same registration.
    let (_, login) = fixture.account.begin_login(Choice::Last).await.unwrap();
    let page = page(&login);
    assert_eq!(page["prompt"], "consent");
    assert_eq!(page["client_id"], "oaiapp_1");
    {
        let mut behavior = fixture.service.behavior.lock().unwrap();
        behavior.scope = PLAN_SCOPES.into();
        behavior.nonce = Some(page["nonce"].clone());
    }
    fixture.browser(&page, "code=two").await;
    fixture.settled().await;
    assert_eq!(
        fixture.status().await.account.status,
        AccountStatus::Chatgpt
    );
}

#[tokio::test]
async fn running_work_shares_one_renewal_and_an_abandoned_caller_keeps_its_token() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let first = fixture.token().unwrap();
    fixture.set_expiry(5);
    fixture.service.behavior.lock().unwrap().renewal_delay = Duration::from_millis(200);
    let (a, _a) = client();
    let (b, _b) = client();
    let leases = tokio::join!(fixture.account.lease(&a), fixture.account.lease(&b));
    assert!(leases.0.is_ok() && leases.1.is_ok());
    let renewals = || {
        fixture
            .requests("/token")
            .into_iter()
            .filter(|form| form["grant_type"] == "refresh_token")
            .count()
    };
    assert_eq!(renewals(), 1);
    let second = fixture.token().unwrap();
    assert_ne!(first, second);

    // A cancelled call must not lose the refresh token it was waiting for.
    fixture.set_expiry(5);
    let abandoned = tokio::time::timeout(Duration::from_millis(50), fixture.account.ready()).await;
    assert!(abandoned.is_err());
    tokio::time::timeout(Duration::from_secs(5), async {
        while fixture.token().unwrap() == second {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let saved = fixture.account.store.read().unwrap().session.unwrap();
    assert_eq!(Some(saved.access), fixture.token());
}

#[tokio::test]
async fn an_outage_keeps_the_sign_in_and_only_a_refusal_ends_it() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    fixture.service.behavior.lock().unwrap().refuse_renewal = Some((503, "busy"));
    fixture.set_expiry(300);
    fixture.account.ready().await.unwrap();
    fixture.set_expiry(5);
    let error = fixture.account.ready().await.unwrap_err();
    assert!(error.contains("couldn't reach"), "{error}");
    assert_eq!(
        fixture.status().await.account.status,
        AccountStatus::Chatgpt
    );

    fixture.service.behavior.lock().unwrap().refuse_renewal = Some((400, "invalid_grant"));
    let error = fixture.account.ready().await.unwrap_err();
    assert!(error.contains("has ended"), "{error}");
    let status = fixture.status().await;
    assert_eq!(status.account.status, AccountStatus::SignedOut);
    assert!(status.error.unwrap().contains("Sign in again"));
    assert!(fixture.token().is_none());
    // Signing in again needs no new registration.
    let (_, login) = fixture.account.begin_login(Choice::Last).await.unwrap();
    assert_eq!(page(&login)["client_id"], "oaiapp_1");
}

#[tokio::test]
async fn an_automation_waits_until_the_person_allows_it() {
    struct Unlimited;
    impl crate::usage_allowance::Meter for Unlimited {
        fn reserve(
            &self,
            _: crate::usage_allowance::Class,
            _: &str,
            _: u64,
            _: u64,
        ) -> Result<i64, String> {
            Ok(1)
        }
        fn settle(&self, _: i64, _: &str, _: [u64; 4]) -> Result<(), String> {
            Ok(())
        }
    }
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let (runtime, _server) = client();
    let automated = || {
        crate::usage_allowance::CURRENT.scope(
            Some(Arc::new(Unlimited) as crate::usage_allowance::Allowance),
            fixture.account.lease(&runtime),
        )
    };
    assert_eq!(automated().await.unwrap_err(), AUTOMATIONS_OFF);
    // The person's own work needs no second permission.
    drop(fixture.account.lease(&runtime).await.unwrap());
    fixture.account.note_seen("automations").unwrap();
    drop(automated().await.unwrap());
}

#[tokio::test]
async fn changing_accounts_waits_for_work_then_closes_every_runtime() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    fixture.account.note_seen("welcome").unwrap();
    assert!(fixture.account.note_seen("anything else").is_err());
    let (runtime, _server) = client();
    let lease = fixture.account.lease(&runtime).await.unwrap();
    assert!(fixture.account.begin_login(Choice::Another).await.is_err());
    assert!(fixture.account.logout().await.is_err());
    drop(lease);

    fixture.service.behavior.lock().unwrap().subject = "bob".into();
    // The saved registration belongs to someone else, so it can't become Bob's.
    fixture.sign_in(Choice::Last, "code=two").await;
    let status = fixture.status().await;
    assert_eq!(
        status.account.email.as_deref(),
        Some("alice@example.invalid")
    );
    assert!(status
        .sign_in_error
        .unwrap()
        .contains("different ChatGPT account"));
    assert!(!runtime.is_closed());

    fixture
        .sign_in(Choice::Another, "code=three&client_id=oaiapp_2")
        .await;
    let status = fixture.status().await;
    assert_eq!(status.account.email.as_deref(), Some("bob@example.invalid"));
    assert!(status.seen.is_empty(), "Bob hasn't seen the note");
    assert!(runtime.is_closed(), "it may hold Alice's token");
    assert_eq!(status.existing_accounts.len(), 1);
    assert_eq!(status.existing_accounts[0].source, "oaiapp_1");
    assert_eq!(fixture.requests("/revoke")[0]["client_id"], "oaiapp_1");
}

#[tokio::test]
async fn signing_out_removes_the_tokens_even_when_openai_cannot_confirm() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let refresh = fixture.account.session().unwrap().refresh;
    fixture.service.behavior.lock().unwrap().refuse_revocation = true;
    let error = fixture.account.logout().await.unwrap_err();
    assert!(error.contains("disconnect Pipeline"), "{error}");
    assert_eq!(fixture.requests("/revoke")[0]["token"], refresh);
    assert!(fixture.token().is_none());
    assert_eq!(
        fixture.status().await.account.status,
        AccountStatus::SignedOut
    );

    fixture.service.behavior.lock().unwrap().refuse_revocation = false;
    fixture.sign_in(Choice::Last, "code=two").await;
    fixture.account.note_seen("welcome").unwrap();
    fixture.account.note_seen("automations").unwrap();
    fixture.account.logout().await.unwrap();
    let saved = fixture.account.store.read().unwrap();
    assert!(saved.session.is_none());
    // The way to take back what automations were allowed.
    assert_eq!(saved.seen, ["welcome"]);
}

#[tokio::test]
async fn signing_in_again_keeps_what_the_same_person_allowed() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    fixture.account.note_seen("automations").unwrap();
    fixture.service.behavior.lock().unwrap().refuse_renewal = Some((400, "invalid_grant"));
    fixture.set_expiry(5);
    assert!(fixture.account.ready().await.is_err());
    fixture.service.behavior.lock().unwrap().refuse_renewal = None;
    fixture.sign_in(Choice::Last, "code=two").await;
    assert_eq!(fixture.status().await.seen, ["automations"]);

    // Someone else's account has allowed nothing.
    fixture.service.behavior.lock().unwrap().subject = "bob".into();
    fixture
        .sign_in(Choice::Another, "code=three&client_id=oaiapp_2")
        .await;
    assert!(fixture.status().await.seen.is_empty());
}

#[tokio::test]
async fn a_new_account_never_gets_a_token_the_old_one_was_renewing() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    fixture.set_expiry(5);
    let (_, login) = fixture.account.begin_login(Choice::Another).await.unwrap();
    let page = page(&login);
    assert!(fixture.account.renewal_due());
    fixture.service.behavior.lock().unwrap().renewal_delay = Duration::from_millis(500);
    let account = fixture.account.clone();
    let renewing = tokio::spawn(async move { account.renew().await });
    tokio::time::timeout(Duration::from_secs(5), async {
        while fixture.account.serial.try_lock().is_ok() || fixture.requests("/token").len() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    {
        let mut behavior = fixture.service.behavior.lock().unwrap();
        behavior.subject = "bob".into();
        behavior.nonce = Some(page["nonce"].clone());
    }
    fixture.browser(&page, "code=two&client_id=oaiapp_2").await;
    fixture.settled().await;
    renewing.await.unwrap().unwrap();
    let bob = fixture.account.session().unwrap();
    assert_eq!(bob.registration.subject, "bob");
    let exchanges = fixture.requests("/token");
    assert_eq!(exchanges[1]["grant_type"], "refresh_token");
    assert_ne!(bob.refresh, "refresh-0");
    assert_eq!(Some(&bob.access), fixture.token().as_ref());
    let saved = fixture.account.store.read().unwrap().session.unwrap();
    assert_eq!(saved.access, bob.access);
    // Alice's newest token was ended, not the one her renewal had just spent.
    assert_eq!(fixture.requests("/revoke").len(), 1);
    let ended = &fixture.requests("/revoke")[0];
    assert_eq!(ended["client_id"], "oaiapp_1");
    assert_ne!(ended["token"], exchanges[1]["refresh_token"]);
    assert_ne!(ended["token"], bob.refresh);
}

#[tokio::test]
async fn a_declined_second_sign_in_says_nothing_against_the_account_in_use() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    fixture
        .sign_in(Choice::Another, "error=access_denied")
        .await;
    let status = fixture.status().await;
    assert_eq!(status.account.status, AccountStatus::Chatgpt);
    assert!(status.sign_in_error.unwrap().contains("cancelled"));
    assert!(locked(&fixture.account.problem).is_none());
    fixture.set_expiry(5);
    fixture.account.ready().await.unwrap();
    assert!(fixture.status().await.sign_in_error.is_none());
}

#[tokio::test]
async fn a_failed_save_still_gives_codex_the_new_token_and_is_tried_again() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let old = fixture.token().unwrap();
    let saved = fixture.temp.path().join("chatgpt/account.enc");
    std::fs::remove_file(&saved).unwrap();
    std::fs::create_dir_all(saved.join("in-the-way")).unwrap();
    fixture.set_expiry(5);
    fixture.account.ready().await.unwrap();
    let new = fixture.token().unwrap();
    assert_ne!(new, old);
    fixture.account.keep().await;
    assert!(*locked(&fixture.account.unsaved));

    std::fs::remove_dir_all(&saved).unwrap();
    fixture.account.keep().await;
    assert!(!*locked(&fixture.account.unsaved));
    let kept = fixture.account.store.read().unwrap().session.unwrap();
    assert_eq!(kept.access, new);
}

#[tokio::test]
async fn work_during_a_sign_in_is_told_about_it_and_a_review_waits() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let (login, _browser) = fixture.account.begin_login(Choice::Another).await.unwrap();
    let (runtime, _server) = client();
    assert_eq!(
        fixture.account.lease(&runtime).await.unwrap_err(),
        SIGN_IN_WAITING
    );
    assert_eq!(fixture.account.models().await.unwrap_err(), SIGN_IN_WAITING);
    let review = fixture.account.connect_when_free(async { Ok(()) });
    tokio::pin!(review);
    assert!(tokio::time::timeout(Duration::from_millis(50), &mut review)
        .await
        .is_err());
    fixture
        .account
        .cancel_login(&login.login_id, None)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), review)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn work_that_waited_for_a_sign_in_gets_a_runtime_that_stays_open() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let (before, _server) = client();
    fixture.account.attach(&before).await;
    let (_, login) = fixture.account.begin_login(Choice::Another).await.unwrap();
    let page = page(&login);
    {
        let mut behavior = fixture.service.behavior.lock().unwrap();
        behavior.subject = "bob".into();
        behavior.nonce = Some(page["nonce"].clone());
    }
    let connect = async {
        let (runtime, server) = client();
        fixture.account.attach(&runtime).await;
        Ok((runtime, server))
    };
    let review = fixture.account.connect_when_free(connect);
    tokio::pin!(review);
    assert!(tokio::time::timeout(Duration::from_millis(50), &mut review)
        .await
        .is_err());
    fixture.browser(&page, "code=two&client_id=oaiapp_2").await;
    let ((runtime, _server), held) = tokio::time::timeout(Duration::from_secs(10), review)
        .await
        .unwrap()
        .unwrap();
    // The sign-in closed what ran on the other account, and only that.
    assert!(before.is_closed());
    assert!(!runtime.is_closed());
    let lease = fixture.account.lease(&runtime).await.unwrap();
    drop(held);
    assert_eq!(
        fixture.account.begin_login(Choice::Last).await.err(),
        Some(BUSY.to_string())
    );
    drop(lease);
}

#[tokio::test]
async fn models_already_read_stay_known_while_a_sign_in_waits() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let known = fixture.account.models().await.unwrap();
    let _login = fixture.account.begin_login(Choice::Another).await.unwrap();
    assert_eq!(
        fixture.account.models().await.unwrap().models.len(),
        known.models.len()
    );
}

#[tokio::test]
async fn a_sign_in_this_computer_can_only_half_keep_leaves_the_account_in_use() {
    let fixture = fixture().await;
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let access = fixture.account.store.access();
    std::fs::remove_file(&access).unwrap();
    std::fs::create_dir_all(access.join("in-the-way")).unwrap();
    fixture.service.behavior.lock().unwrap().subject = "bob".into();
    fixture
        .sign_in(Choice::Another, "code=two&client_id=oaiapp_2")
        .await;
    assert!(fixture.status().await.sign_in_error.is_some());
    let session = fixture.account.session().unwrap();
    assert_eq!(session.registration.client_id, "oaiapp_1");
    // The next start must not open the account whose sign-in failed.
    let saved = fixture.account.store.read().unwrap().session.unwrap();
    assert_eq!(saved.registration.client_id, "oaiapp_1");

    std::fs::remove_dir_all(&access).unwrap();
    fixture.account.keep().await;
    assert_eq!(fixture.token(), Some(session.access));
}

#[test]
fn a_command_is_told_that_the_app_may_be_the_one_using_chatgpt() {
    assert!(in_use(true).contains("Quit the app"));
    assert!(!in_use(false).contains("Quit the app"));
}

#[tokio::test]
async fn a_restart_keeps_the_sign_in_and_only_one_process_owns_it() {
    let Fixture {
        temp,
        service,
        account,
    } = fixture().await;
    let fixture = Fixture {
        temp,
        service,
        account,
    };
    fixture
        .sign_in(Choice::Last, "code=one&client_id=oaiapp_1")
        .await;
    let root = fixture.temp.path().join("chatgpt");
    let second = ChatgptAccount::open(
        root.clone(),
        fixture.temp.path().to_path_buf(),
        Service::openai().unwrap(),
        Store::with_key(&root, || Ok([3; 32])).unwrap(),
    );
    assert_eq!(second.err().unwrap(), ACCOUNT_IN_USE);
    let Fixture {
        temp,
        service,
        account,
    } = fixture;
    account.store.publish(None).unwrap();
    // The finished sign-in's task may still be letting go of the account.
    while Arc::strong_count(&account) > 1 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    drop(account);
    let restarted = open(&temp, &service);
    assert_eq!(
        restarted.status(false).await.unwrap().account.status,
        AccountStatus::Chatgpt
    );
    assert!(store::read_access(&restarted.store.access()).is_some());
}

/// The hand-off OpenAI keeps for its own use must not come back.
#[test]
fn no_code_uses_the_internal_token_login() {
    let banned = ["chatgptAuth", "Tokens"].concat();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(!text.contains(&banned), "{}", path.display());
            }
        }
    }
}
