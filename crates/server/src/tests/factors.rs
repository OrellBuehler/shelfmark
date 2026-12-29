use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair};
use shelfmark_accounts::{now, totp_code};

use super::*;

const SITE: &str = "books.example.com";
const ORIGIN: &str = "https://books.example.com";
const PRESENT: u8 = 1;
const VERIFIED: u8 = 4;
const NEW: u8 = 64;
const HALF_MINUTE: i64 = 30_000;

struct Phone {
    key: EcdsaKeyPair,
    id: Vec<u8>,
    site: String,
    origin: String,
    owner: Option<String>,
    verifies: bool,
    uses: u32,
}

fn text(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn sha(bytes: &[u8]) -> Vec<u8> {
    digest(&SHA256, bytes).as_ref().to_vec()
}

impl Phone {
    fn new(id: &[u8]) -> Self {
        let random = SystemRandom::new();
        let algorithm = &ECDSA_P256_SHA256_ASN1_SIGNING;
        let key = EcdsaKeyPair::generate_pkcs8(algorithm, &random).unwrap();
        Phone {
            key: EcdsaKeyPair::from_pkcs8(algorithm, key.as_ref(), &random).unwrap(),
            id: id.to_vec(),
            site: SITE.into(),
            origin: ORIGIN.into(),
            owner: None,
            verifies: true,
            uses: 0,
        }
    }

    fn client(&self, kind: &str, options: &Value) -> Vec<u8> {
        json!({ "type": kind, "challenge": options["challenge"], "origin": self.origin })
            .to_string()
            .into_bytes()
    }

    fn proof(&self, flags: u8) -> Vec<u8> {
        let mut proof = sha(self.site.as_bytes());
        proof.push(flags | PRESENT | if self.verifies { VERIFIED } else { 0 });
        proof.extend(self.uses.to_be_bytes());
        proof
    }

    fn register(&mut self, options: &Value) -> Value {
        self.owner = Some(options["user"]["id"].as_str().unwrap().to_string());
        let public = self.key.public_key().as_ref();
        let mut data = self.proof(NEW);
        data.extend([0; 16]);
        data.extend((self.id.len() as u16).to_be_bytes());
        data.extend(&self.id);
        data.extend([0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20]);
        data.extend(&public[1..33]);
        data.extend([0x22, 0x58, 0x20]);
        data.extend(&public[33..]);
        let mut attestation = b"\xa3\x63fmt\x64none\x67attStmt\xa0\x68authData\x58".to_vec();
        attestation.push(data.len() as u8);
        attestation.extend(data);
        json!({
            "id": text(&self.id),
            "rawId": text(&self.id),
            "type": "public-key",
            "response": {
                "attestationObject": text(&attestation),
                "clientDataJSON": text(&self.client("webauthn.create", options)),
            },
            "extensions": {},
        })
    }

    fn sign(&mut self, options: &Value) -> Value {
        self.uses += 1;
        let client = self.client("webauthn.get", options);
        let data = self.proof(0);
        let signed = [data.clone(), sha(&client)].concat();
        let signature = self.key.sign(&SystemRandom::new(), &signed).unwrap();
        json!({
            "id": text(&self.id),
            "rawId": text(&self.id),
            "type": "public-key",
            "response": {
                "authenticatorData": text(&data),
                "clientDataJSON": text(&client),
                "signature": text(signature.as_ref()),
                "userHandle": self.owner,
            },
            "extensions": {},
        })
    }
}

fn from_site(mut request: Request<Body>, origin: &str) -> Request<Body> {
    request
        .headers_mut()
        .insert(header::ORIGIN, origin.parse().unwrap());
    request
}

async fn ask(f: &Fixture, uri: &str, cookie: Option<&str>, body: Value) -> Reply {
    let request = post(&format!("/api/v1/{uri}"), cookie, body.to_string());
    send(&f.app, from_site(request, ORIGIN)).await
}

async fn wait() {
    tokio::time::sleep(PENALTY).await;
}

fn unbase32(text: &str) -> Vec<u8> {
    let mut bits = 0u64;
    let mut known = 0;
    let mut bytes = Vec::new();
    for letter in text.bytes() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            _ => letter - b'2' + 26,
        };
        bits = (bits << 5) | u64::from(value);
        known += 5;
        if known >= 8 {
            known -= 8;
            bytes.push((bits >> known) as u8);
        }
    }
    bytes
}

async fn with_two_factor(f: &Fixture, cookie: &str) -> (Vec<u8>, Vec<String>) {
    let password = json!({ "password": PASSWORD });
    let started = ask(f, "account/two-factor", Some(cookie), password).await;
    assert_eq!(started.status, StatusCode::OK);
    let secret = unbase32(started.json()["secret"].as_str().unwrap());
    let code = json!({ "code": totp_code(&secret, now() - HALF_MINUTE) });
    let on = ask(f, "account/two-factor/confirm", Some(cookie), code).await;
    assert_eq!(on.status, StatusCode::OK);
    let codes = on.json()["codes"].as_array().unwrap().clone();
    let codes = codes.iter().map(|c| c.as_str().unwrap().to_string());
    (secret, codes.collect())
}

async fn enter(f: &Fixture, code: Option<&str>) -> Reply {
    let body = json!({ "name": ADMIN, "password": PASSWORD, "code": code });
    ask(f, "login", None, body).await
}

async fn add_passkey(f: &Fixture, cookie: &str, phone: &mut Phone) -> Reply {
    let password = json!({ "password": PASSWORD });
    let asked = ask(f, "account/passkeys/start", Some(cookie), password).await;
    assert_eq!(asked.status, StatusCode::OK);
    let asked = asked.json();
    let credential = phone.register(&asked["options"]);
    let body = json!({ "id": asked["id"], "name": "Phone", "credential": credential });
    ask(f, "account/passkeys", Some(cookie), body).await
}

async fn sign_in_with(f: &Fixture, phone: &mut Phone) -> Reply {
    let asked = ask(f, "login/passkey/start", None, json!({})).await;
    assert_eq!(asked.status, StatusCode::OK);
    let asked = asked.json();
    let body = json!({ "id": asked["id"], "credential": phone.sign(&asked["options"]) });
    ask(f, "login/passkey", None, body).await
}

async fn methods(f: &Fixture, cookie: &str) -> Value {
    let reply = send(&f.app, get("/api/v1/account/sign-in-methods", Some(cookie))).await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.json()
}

#[tokio::test(start_paused = true)]
async fn with_two_factor_on_a_password_needs_a_code() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let started = ask(
        &f,
        "account/two-factor",
        Some(&cookie),
        json!({ "password": "wrong" }),
    )
    .await;
    assert_eq!(started.status, StatusCode::FORBIDDEN);
    wait().await;
    let started = ask(
        &f,
        "account/two-factor",
        Some(&cookie),
        json!({ "password": PASSWORD }),
    )
    .await
    .json();
    let secret = started["secret"].as_str().unwrap();
    let uri = format!("otpauth://totp/Shelfmark:admin?secret={secret}&issuer=Shelfmark");
    assert_eq!(started["uri"], uri);
    let wrong = json!({ "code": "12345" });
    let wrong = ask(&f, "account/two-factor/confirm", Some(&cookie), wrong).await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert_eq!(enter(&f, None).await.status, StatusCode::NO_CONTENT);

    let (secret, codes) = with_two_factor(&f, &cookie).await;
    assert_eq!(
        methods(&f, &cookie).await,
        json!({ "twoFactor": true, "recoveryCodes": 10, "passkeys": [] })
    );
    let asked = enter(&f, None).await;
    assert_eq!(asked.status, StatusCode::FORBIDDEN);
    assert_eq!(asked.json()["reason"], "code");
    assert!(asked.headers.get(header::SET_COOKIE).is_none());
    let code = totp_code(&secret, now());
    let right = enter(&f, Some(&code)).await;
    assert_eq!(right.status, StatusCode::NO_CONTENT, "asking sets no pause");
    let used = enter(&f, Some(&code)).await;
    assert_eq!(used.status, StatusCode::FORBIDDEN);
    assert!(used.json()["error"].as_str().unwrap().contains("already"));
    assert_eq!(
        enter(&f, Some("1")).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    wait().await;
    let wrong = json!({ "name": ADMIN, "password": "wrong", "code": codes[0] });
    let wrong = ask(&f, "login", None, wrong).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert!(wrong.json().get("reason").is_none());
    wait().await;
    for _ in 0..5 {
        let wrong = enter(&f, Some("1")).await;
        assert_eq!(
            wrong.json(),
            json!({ "error": "Wrong code", "reason": "code" })
        );
        wait().await;
    }
    let locked = enter(&f, Some("1")).await;
    assert_eq!(locked.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(locked.header(header::RETRY_AFTER), "30");
    wait().await;
    let recovered = enter(&f, Some(&codes[0])).await;
    assert_eq!(recovered.status, StatusCode::NO_CONTENT);
    assert_eq!(methods(&f, &cookie).await["recoveryCodes"], 9);

    let password = json!({ "password": PASSWORD });
    let fresh = ask(
        &f,
        "account/recovery-codes",
        Some(&cookie),
        password.clone(),
    )
    .await;
    assert_eq!(fresh.json()["codes"].as_array().unwrap().len(), 10);
    let off = ask(&f, "account/two-factor/remove", Some(&cookie), password).await;
    assert_eq!(off.status, StatusCode::NO_CONTENT);
    assert_eq!(enter(&f, None).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test(start_paused = true)]
async fn an_audiobook_app_cannot_go_around_the_code() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let (secret, _) = with_two_factor(&f, &cookie).await;
    let enter = async |password: String| {
        let body = json!({ "username": ADMIN, "password": password });
        let request = Request::post("/login").header(header::CONTENT_TYPE, "application/json");
        let request = request.body(Body::from(body.to_string())).unwrap();
        let status = send(&f.app, request).await.status;
        wait().await;
        status
    };
    assert_eq!(enter(PASSWORD.into()).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        enter(format!("{PASSWORD}000")).await,
        StatusCode::UNAUTHORIZED
    );
    let right = format!("{PASSWORD}{}", totp_code(&secret, now()));
    assert_eq!(enter(right).await, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn a_passkey_signs_in_without_a_password_or_a_code() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let mut phone = Phone::new(b"phone");
    let added = add_passkey(&f, &cookie, &mut phone).await;
    assert_eq!(added.status, StatusCode::CREATED, "{}", added.json());
    assert_eq!(added.json()["name"], "Phone");
    assert_eq!(added.json()["site"], SITE);
    with_two_factor(&f, &cookie).await;

    let entered = sign_in_with(&f, &mut phone).await;
    assert_eq!(entered.status, StatusCode::NO_CONTENT);
    let own = entered.header(header::SET_COOKIE);
    assert!(own.contains("HttpOnly") && own.contains("Secure"), "{own}");
    let own = own.split(';').next().unwrap();
    let session = send(&f.app, get("/api/session", Some(own))).await.json();
    assert_eq!(session["user"]["name"], ADMIN);
    let known = methods(&f, own).await;
    assert!(known["passkeys"][0]["lastUsed"].is_i64());
    let entered = sign_in_with(&f, &mut phone).await;
    assert_eq!(entered.status, StatusCode::NO_CONTENT);

    let asked = ask(
        &f,
        "account/passkeys/start",
        Some(&cookie),
        json!({ "password": PASSWORD }),
    )
    .await
    .json();
    let options = &asked["options"];
    assert_eq!(options["excludeCredentials"][0]["id"], text(b"phone"));
    assert_eq!(options["user"]["id"], json!(phone.owner));
    let wanted = &options["authenticatorSelection"];
    assert_eq!(wanted["residentKey"], "required");
    assert_eq!(wanted["userVerification"], "required");

    let id = known["passkeys"][0]["id"].as_i64().unwrap();
    let uri = format!("/api/v1/account/passkeys/{id}");
    let removed = send(&f.app, api("DELETE", &uri, &cookie, json!({}))).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    let refused = sign_in_with(&f, &mut phone).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test(start_paused = true)]
async fn a_passkey_is_refused_unless_everything_fits() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    let mut phone = Phone::new(b"phone");
    add_passkey(&f, &cookie, &mut phone).await;

    let asked = ask(&f, "login/passkey/start", None, json!({})).await.json();
    let signed = json!({ "id": asked["id"], "credential": phone.sign(&asked["options"]) });
    let first = ask(&f, "login/passkey", None, signed.clone()).await;
    assert_eq!(first.status, StatusCode::NO_CONTENT);
    let again = ask(&f, "login/passkey", None, signed.clone()).await;
    assert_eq!(
        again.status,
        StatusCode::BAD_REQUEST,
        "a request works once"
    );
    let other = ask(&f, "login/passkey/start", None, json!({})).await.json();
    let moved = json!({ "id": other["id"], "credential": signed["credential"] });
    let moved = ask(&f, "login/passkey", None, moved).await;
    assert_eq!(moved.status, StatusCode::BAD_REQUEST, "another challenge");

    let asked = ask(&f, "login/passkey/start", None, json!({})).await.json();
    let signed = json!({ "id": asked["id"], "credential": phone.sign(&asked["options"]) });
    tokio::time::advance(Duration::from_secs(301)).await;
    let late = ask(&f, "login/passkey", None, signed).await;
    assert_eq!(late.status, StatusCode::BAD_REQUEST, "too late");

    phone.verifies = false;
    let refused = sign_in_with(&f, &mut phone).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "no fingerprint");
    phone.verifies = true;
    phone.origin = "https://evil.example.com".into();
    let refused = sign_in_with(&f, &mut phone).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "another page");
    phone.origin = ORIGIN.into();
    phone.site = "evil.example.com".into();
    let refused = sign_in_with(&f, &mut phone).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "another site");
    phone.site = SITE.into();
    phone.uses = 0;
    let refused = sign_in_with(&f, &mut phone).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "a copied key");
    phone.uses = 100;
    let mut thief = Phone::new(b"phone");
    thief.owner = phone.owner.clone();
    thief.uses = 200;
    let refused = sign_in_with(&f, &mut thief).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "another key");
    let owner = phone.owner.replace(text(&[7; 16]));
    let refused = sign_in_with(&f, &mut phone).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "another owner");
    phone.owner = owner;
    let right = sign_in_with(&f, &mut phone).await;
    assert_eq!(right.status, StatusCode::NO_CONTENT);

    let asked = ask(
        &f,
        "account/passkeys/start",
        Some(&cookie),
        json!({ "password": PASSWORD }),
    )
    .await
    .json();
    let mut tablet = Phone::new(b"tablet");
    let credential = tablet.register(&asked["options"]);
    let body = json!({ "id": asked["id"], "name": "Tablet", "credential": credential });
    let stolen = ask(&f, "account/passkeys", Some(&mia), body).await;
    assert_eq!(stolen.status, StatusCode::BAD_REQUEST, "asked by another");
    let taken = add_passkey(&f, &mia, &mut Phone::new(b"phone")).await;
    assert_eq!(taken.status, StatusCode::CONFLICT);
    f.accounts
        .update(
            1,
            shelfmark_accounts::Patch {
                password: Some("another password".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let right = sign_in_with(&f, &mut phone).await;
    assert_eq!(right.status, StatusCode::NO_CONTENT, "it needs no password");
}

#[tokio::test(start_paused = true)]
async fn passkeys_need_a_domain_and_the_password() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    for origin in ["http://192.168.1.5:8080", "null", ""] {
        let request = post("/api/login/passkey/start", None, "{}");
        let refused = send(&f.app, from_site(request, origin)).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{origin}");
    }
    let refused = send(&f.app, post("/api/login/passkey/start", None, "{}")).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let wrong = json!({ "password": "wrong" });
    let wrong = ask(&f, "account/passkeys/start", Some(&cookie), wrong).await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    for uri in ["account/passkeys/start", "account/two-factor"] {
        let refused = ask(&f, uri, None, json!({ "password": PASSWORD })).await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{uri}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_admin_takes_lost_sign_in_methods_away() {
    let f = fixture(password, 1 << 20);
    let admin = sign_in(&f.app).await;
    let mia = member(&f, "mia").await;
    add_passkey(&f, &mia, &mut Phone::new(b"phone")).await;
    with_two_factor(&f, &mia).await;
    let users = send(&f.app, get("/api/users", Some(&admin))).await.json();
    assert_eq!(users[0]["twoFactor"], false);
    assert_eq!(users[1]["twoFactor"], true);
    assert_eq!(users[1]["passkeys"], 1);
    let reset = |id: i64, cookie: &str| {
        let uri = format!("/api/v1/users/{id}/sign-in-methods");
        api("DELETE", &uri, cookie, json!({}))
    };
    let denied = send(&f.app, reset(1, &mia)).await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    let missing = send(&f.app, reset(9, &admin)).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let done = send(&f.app, reset(2, &admin)).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT);
    let ended = send(&f.app, get("/api/users", Some(&mia))).await;
    assert_eq!(ended.status, StatusCode::UNAUTHORIZED);
    let mia = sign_in_as(&f.app, "mia", PASSWORD).await;
    assert_eq!(
        methods(&f, &mia).await,
        json!({ "twoFactor": false, "recoveryCodes": 0, "passkeys": [] })
    );
}

#[tokio::test]
async fn behind_a_proxy_there_is_nothing_to_set_up() {
    let f = fixture(proxy, 1 << 20);
    let show = proxied("/api/account/sign-in-methods", Some("ann"));
    let refused = send(&f.app, show).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let start = proxied_post("/api/account/two-factor", "ann", r#"{"password":"x"}"#);
    let refused = send(&f.app, start).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let start = proxied_post("/api/login/passkey/start", "ann", "{}");
    let refused = send(&f.app, start).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(start_paused = true)]
async fn a_passkey_in_the_browser_signs_the_phone_app_in() {
    let f = fixture(password, 1 << 20);
    let cookie = sign_in(&f.app).await;
    let mut phone = Phone::new(b"phone");
    add_passkey(&f, &cookie, &mut phone).await;

    let start = async || ask(&f, "login/app/start", None, json!({})).await.json();
    let mut allow = async |app: &Value| {
        let asked = ask(&f, "login/passkey/start", None, json!({})).await.json();
        let credential = phone.sign(&asked["options"]);
        let body = json!({ "app": app["id"], "id": asked["id"], "credential": credential });
        ask(&f, "login/app/passkey", None, body).await
    };
    let enter = async |app: &Value, code: &Value| {
        let body = json!({ "id": app["id"], "secret": app["secret"], "code": code });
        ask(&f, "login/app", None, body).await
    };

    let app = start().await;
    let early = enter(&app, &json!("")).await;
    assert_eq!(early.status, StatusCode::BAD_REQUEST, "nobody signed in");
    let gone = allow(&app).await;
    assert_eq!(gone.status, StatusCode::BAD_REQUEST, "a request works once");

    let app = start().await;
    let allowed = allow(&app).await;
    assert_eq!(allowed.status, StatusCode::OK);
    assert!(allowed.headers.get(header::SET_COOKIE).is_none());
    let code = &allowed.json()["code"];
    let entered = enter(&app, code).await;
    assert_eq!(entered.status, StatusCode::NO_CONTENT);
    let own = entered.header(header::SET_COOKIE);
    let own = own.split(';').next().unwrap();
    let session = send(&f.app, get("/api/session", Some(own))).await.json();
    assert_eq!(session["user"]["name"], ADMIN);
    assert_eq!(enter(&app, code).await.status, StatusCode::BAD_REQUEST);

    let (mine, other) = (start().await, start().await);
    let code = allow(&other).await.json()["code"].clone();
    let mixed = json!({ "id": other["id"], "secret": mine["secret"] });
    let refused = enter(&mixed, &code).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "not its secret");

    let app = start().await;
    allow(&app).await;
    let refused = enter(&app, &json!("guess")).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "not its code");

    let app = start().await;
    let code = allow(&app).await.json()["code"].clone();
    tokio::time::advance(Duration::from_secs(61)).await;
    let late = enter(&app, &code).await;
    assert_eq!(late.status, StatusCode::BAD_REQUEST, "too late");
}
