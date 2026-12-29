use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::Extension;
use axum::Json;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path as Params, State};
use axum::http::header::ORIGIN;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use ring::rand::{SecureRandom, SystemRandom};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shelfmark_accounts::{Error as AccountsError, now};
use tokio::time::Instant;
use webauthn_rs::prelude::{
    CredentialID, DiscoverableAuthentication, DiscoverableKey, Passkey, PasskeyRegistration,
    PublicKeyCredential, RegisterPublicKeyCredential, Url, Uuid, WebauthnError,
};
use webauthn_rs::{Webauthn, WebauthnBuilder};
use webauthn_rs_proto::ResidentKeyRequirement;

use crate::auth::{Authed, Cookies, Gate, blocking};
use crate::routes::{
    Denied, Reply, Server, admin, agent, error, failure, ip, not_found, origin, parse, signed_in,
    throttled,
};

const PATIENCE: Duration = Duration::from_secs(5 * 60);
const WAY_BACK: Duration = Duration::from_secs(60);
const MAX_CEREMONIES: usize = 10_000;
const ISSUER: &str = "Shelfmark";
const EXPIRED: &str = "This took too long. Try again.";
const UNKNOWN: &str = "This passkey does not belong to an account here";

struct Site {
    name: String,
    webauthn: Webauthn,
}

enum Step {
    Register(i64, Site, PasskeyRegistration),
    SignIn(Site, DiscoverableAuthentication),
    App(String),
    Granted(String, String, i64),
}

struct Ceremony {
    until: Instant,
    step: Step,
}

#[derive(Default)]
pub struct Ceremonies(Mutex<HashMap<String, Ceremony>>);

#[derive(Deserialize, JsonSchema)]
pub(crate) struct PasswordCheck {
    password: String,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct CodeCheck {
    code: String,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct NewPasskey {
    id: String,
    name: String,
    #[schemars(with = "Value")]
    credential: RegisterPublicKeyCredential,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct PasskeyLogin {
    id: String,
    #[schemars(with = "Value")]
    credential: PublicKeyCredential,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct AppPasskeyLogin {
    app: String,
    id: String,
    #[schemars(with = "Value")]
    credential: PublicKeyCredential,
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct AppLogin {
    id: String,
    secret: String,
    code: String,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct AppRequest {
    id: String,
    secret: String,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct AppCode {
    code: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SignInMethods {
    two_factor: bool,
    recovery_codes: i64,
    passkeys: Vec<OwnPasskey>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "Passkey")]
pub(crate) struct OwnPasskey {
    id: i64,
    name: String,
    site: String,
    created: i64,
    last_used: Option<i64>,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct AuthenticatorSetup {
    secret: String,
    uri: String,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct RecoveryCodes {
    codes: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub(crate) struct PasskeyRequest {
    id: String,
    options: Value,
}

fn fresh() -> Result<String, Denied> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "internal error"))?;
    Ok(Uuid::from_bytes(bytes).simple().to_string())
}

fn expired() -> Denied {
    error(StatusCode::BAD_REQUEST, EXPIRED).into()
}

impl Ceremonies {
    fn begin(&self, step: Step) -> Result<String, Denied> {
        let id = fresh()?;
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = Instant::now();
        if open.len() >= MAX_CEREMONIES {
            open.retain(|_, ceremony| ceremony.until > at);
        }
        if open.len() >= MAX_CEREMONIES
            && let Some(oldest) = open
                .iter()
                .min_by_key(|(_, ceremony)| ceremony.until)
                .map(|(id, _)| id.clone())
        {
            open.remove(&oldest);
        }
        let until = at + PATIENCE;
        open.insert(id.clone(), Ceremony { until, step });
        Ok(id)
    }

    fn take(&self, id: &str) -> Result<Step, Denied> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.remove(id)
            .filter(|ceremony| ceremony.until > Instant::now())
            .map(|ceremony| ceremony.step)
            .ok_or_else(expired)
    }

    fn grant(&self, id: &str, user: i64) -> Result<String, Denied> {
        let code = fresh()?;
        let Step::App(secret) = self.take(id)? else {
            return Err(expired());
        };
        let until = Instant::now() + WAY_BACK;
        let step = Step::Granted(secret, code.clone(), user);
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.insert(id.to_string(), Ceremony { until, step });
        Ok(code)
    }
}

impl From<shelfmark_accounts::Passkey> for OwnPasskey {
    fn from(passkey: shelfmark_accounts::Passkey) -> Self {
        OwnPasskey {
            id: passkey.id,
            name: passkey.name,
            site: passkey.site,
            created: passkey.created,
            last_used: passkey.last_used,
        }
    }
}

fn own(server: &Server) -> Result<&Cookies, Denied> {
    match &**server.gate() {
        Gate::Accounts(cookies) => Ok(cookies),
        Gate::Proxy(_) => Err(error(
            StatusCode::BAD_REQUEST,
            "Signing in is managed by the proxy",
        )
        .into()),
    }
}

type Peer = Option<Extension<ConnectInfo<SocketAddr>>>;

async fn confirm(server: &Server, authed: &Authed, info: &Peer, body: &[u8]) -> Result<(), Denied> {
    let cookies = own(server)?;
    let request: PasswordCheck = parse(body)?;
    let keys = cookies
        .enter(&ip(info), &authed.user.name)
        .map_err(throttled)?;
    let (accounts, id) = (server.users().clone(), authed.user.id);
    let right = blocking(move || accounts.has_password(id, &request.password)).await;
    if !matches!(right, Ok(false)) {
        cookies.leave(&keys);
    }
    if !right.map_err(failure)? {
        return Err(error(StatusCode::FORBIDDEN, "Wrong password").into());
    }
    Ok(())
}

async fn with<T: Send + 'static>(
    server: &Server,
    work: impl FnOnce(&shelfmark_accounts::Accounts) -> Result<T, AccountsError> + Send + 'static,
) -> Result<T, Denied> {
    let accounts = server.users().clone();
    blocking(move || work(&accounts))
        .await
        .map_err(|err| failure(err).into())
}

fn site(headers: &HeaderMap) -> Result<Site, Denied> {
    let refused = || {
        error(
            StatusCode::BAD_REQUEST,
            "Passkeys need the server to have a domain name and HTTPS",
        )
    };
    let origin = headers
        .get(ORIGIN)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Url::parse(v).ok())
        .ok_or_else(refused)?;
    let name = origin.domain().ok_or_else(refused)?.to_string();
    let webauthn = WebauthnBuilder::new(&name, &origin)
        .and_then(|builder| builder.rp_name(ISSUER).timeout(PATIENCE).build())
        .map_err(|_| refused())?;
    Ok(Site { name, webauthn })
}

fn rejected(err: WebauthnError) -> Denied {
    eprintln!("shelfmark-server: could not accept a passkey: {err}");
    error(
        StatusCode::BAD_REQUEST,
        "The passkey could not be verified. Try again.",
    )
    .into()
}

fn broken(err: impl std::fmt::Display) -> Denied {
    eprintln!("shelfmark-server: {err}");
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal error").into()
}

pub(crate) async fn show(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
) -> Reply {
    own(&server)?;
    let id = authed.user.id;
    let methods = with(&server, move |accounts| {
        let factors = accounts.factors(id)?;
        Ok(SignInMethods {
            two_factor: factors.totp,
            recovery_codes: factors.recovery_codes,
            passkeys: accounts
                .passkeys(id)?
                .into_iter()
                .map(OwnPasskey::from)
                .collect(),
        })
    })
    .await?;
    Ok(Json(methods).into_response())
}

pub(crate) async fn start_two_factor(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    info: Peer,
    body: Bytes,
) -> Reply {
    confirm(&server, &authed, &info, &body).await?;
    let id = authed.user.id;
    let secret = with(&server, move |accounts| accounts.start_totp(id)).await?;
    let mut uri = Url::parse("otpauth://totp").map_err(broken)?;
    uri.path_segments_mut()
        .map_err(|()| broken("no path in otpauth"))?
        .push(&format!("{ISSUER}:{}", authed.user.name));
    uri.set_query(Some(&format!("secret={secret}&issuer={ISSUER}")));
    Ok(Json(AuthenticatorSetup {
        secret,
        uri: uri.into(),
    })
    .into_response())
}

pub(crate) async fn confirm_two_factor(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    body: Bytes,
) -> Reply {
    own(&server)?;
    let (request, id): (CodeCheck, _) = (parse(&body)?, authed.user.id);
    let codes = with(&server, move |accounts| {
        accounts.confirm_totp(id, &request.code, now())
    })
    .await?;
    match codes {
        Some(codes) => Ok(Json(RecoveryCodes { codes }).into_response()),
        None => Err(error(
            StatusCode::FORBIDDEN,
            "Wrong code. Check that the clock of your phone is right.",
        )
        .into()),
    }
}

pub(crate) async fn remove_two_factor(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    info: Peer,
    body: Bytes,
) -> Reply {
    confirm(&server, &authed, &info, &body).await?;
    let id = authed.user.id;
    with(&server, move |accounts| accounts.remove_totp(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub(crate) async fn renew_recovery_codes(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    info: Peer,
    body: Bytes,
) -> Reply {
    confirm(&server, &authed, &info, &body).await?;
    let id = authed.user.id;
    let codes = with(&server, move |accounts| accounts.renew_recovery_codes(id)).await?;
    Ok(Json(RecoveryCodes { codes }).into_response())
}

pub(crate) async fn start_passkey(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    info: Peer,
    headers: HeaderMap,
    body: Bytes,
) -> Reply {
    let site = site(&headers)?;
    confirm(&server, &authed, &info, &body).await?;
    let (id, known) = (authed.user.id, site.name.clone());
    let (handle, known) = with(&server, move |accounts| {
        Ok((accounts.handle(id)?, accounts.credential_ids(id, &known)?))
    })
    .await?;
    let known = known.into_iter().map(CredentialID::from).collect();
    let name = &authed.user.name;
    let (mut asked, state) = site
        .webauthn
        .start_passkey_registration(Uuid::from_bytes(handle), name, name, Some(known))
        .map_err(rejected)?;
    if let Some(wanted) = &mut asked.public_key.authenticator_selection {
        wanted.resident_key = Some(ResidentKeyRequirement::Required);
        wanted.require_resident_key = true;
    }
    let options = serde_json::to_value(asked.public_key).map_err(broken)?;
    let id = own(&server)?
        .ceremonies
        .begin(Step::Register(id, site, state))?;
    Ok(Json(PasskeyRequest { id, options }).into_response())
}

pub(crate) async fn add_passkey(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    body: Bytes,
) -> Reply {
    let request: NewPasskey = parse(&body)?;
    let user = authed.user.id;
    let Step::Register(owner, site, state) = own(&server)?.ceremonies.take(&request.id)? else {
        return Err(expired());
    };
    if owner != user {
        return Err(expired());
    }
    let passkey = site
        .webauthn
        .finish_passkey_registration(&request.credential, &state)
        .map_err(rejected)?;
    let credential = serde_json::to_string(&passkey).map_err(broken)?;
    let added = with(&server, move |accounts| {
        let id = passkey.cred_id().as_slice();
        accounts.add_passkey(user, &request.name, &site.name, id, &credential, now())
    })
    .await?;
    Ok((StatusCode::CREATED, Json(OwnPasskey::from(added))).into_response())
}

pub(crate) async fn remove_passkey(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    own(&server)?;
    let user = authed.user.id;
    with(&server, move |accounts| accounts.remove_passkey(user, id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub(crate) async fn start_sign_in(State(server): State<Server>, headers: HeaderMap) -> Reply {
    let cookies = own(&server)?;
    let site = site(&headers)?;
    let (asked, state) = site
        .webauthn
        .start_discoverable_authentication()
        .map_err(rejected)?;
    let options = serde_json::to_value(asked.public_key).map_err(broken)?;
    let id = cookies.ceremonies.begin(Step::SignIn(site, state))?;
    Ok(Json(PasskeyRequest { id, options }).into_response())
}

async fn recognise(
    server: &Server,
    info: Peer,
    headers: &HeaderMap,
    request: PasskeyLogin,
) -> Result<i64, Denied> {
    let Step::SignIn(site, state) = own(server)?.ceremonies.take(&request.id)? else {
        return Err(expired());
    };
    let from = origin(info.map(|Extension(ConnectInfo(peer))| peer), headers);
    println!("passkey sign-in attempt from {from}");
    let (handle, credential_id) = site
        .webauthn
        .identify_discoverable_authentication(&request.credential)
        .map_err(rejected)?;
    let credential_id = credential_id.to_vec();
    let found = with(server, move |accounts| accounts.present(&credential_id)).await?;
    let Some(found) = found
        .filter(|found| found.handle == *handle.as_bytes())
        .filter(|found| found.site == site.name)
    else {
        return Err(error(StatusCode::UNAUTHORIZED, UNKNOWN).into());
    };
    let mut passkey: Passkey = serde_json::from_str(&found.credential).map_err(broken)?;
    let result = site
        .webauthn
        .finish_discoverable_authentication_v2(
            &request.credential,
            state,
            &DiscoverableKey::from(&passkey),
        )
        .map_err(rejected)?;
    passkey.update_credential(&result);
    let credential = serde_json::to_string(&passkey).map_err(broken)?;
    let known = with(server, move |accounts| {
        accounts.used_passkey(found.id, &credential, now())
    });
    if !known.await? {
        return Err(error(StatusCode::UNAUTHORIZED, UNKNOWN).into());
    }
    Ok(found.user.id)
}

async fn begin(server: &Server, headers: &HeaderMap, user: i64) -> Reply {
    let agent = agent(headers);
    let token = with(server, move |accounts| accounts.begin(user, &agent, now())).await?;
    Ok(signed_in(&token, own(server)?.secure))
}

pub(crate) async fn sign_in(
    State(server): State<Server>,
    info: Peer,
    headers: HeaderMap,
    body: Bytes,
) -> Reply {
    let user = recognise(&server, info, &headers, parse(&body)?).await?;
    begin(&server, &headers, user).await
}

pub(crate) async fn start_app(State(server): State<Server>) -> Reply {
    let secret = fresh()?;
    let id = own(&server)?.ceremonies.begin(Step::App(secret.clone()))?;
    Ok(Json(AppRequest { id, secret }).into_response())
}

pub(crate) async fn let_app_in(
    State(server): State<Server>,
    info: Peer,
    headers: HeaderMap,
    body: Bytes,
) -> Reply {
    let request: AppPasskeyLogin = parse(&body)?;
    let login = PasskeyLogin {
        id: request.id,
        credential: request.credential,
    };
    let user = recognise(&server, info, &headers, login).await?;
    let code = own(&server)?.ceremonies.grant(&request.app, user)?;
    Ok(Json(AppCode { code }).into_response())
}

pub(crate) async fn sign_app_in(
    State(server): State<Server>,
    headers: HeaderMap,
    body: Bytes,
) -> Reply {
    let request: AppLogin = parse(&body)?;
    match own(&server)?.ceremonies.take(&request.id)? {
        Step::Granted(secret, code, user) if secret == request.secret && code == request.code => {
            begin(&server, &headers, user).await
        }
        _ => Err(expired()),
    }
}

pub(crate) async fn reset(
    State(server): State<Server>,
    Extension(authed): Extension<Authed>,
    Params(id): Params<i64>,
) -> Reply {
    admin(&authed)?;
    if matches!(&**server.gate(), Gate::Proxy(_)) {
        return Ok(not_found());
    }
    with(&server, move |accounts| accounts.reset_factors(id)).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
