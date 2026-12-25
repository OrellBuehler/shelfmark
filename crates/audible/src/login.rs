use std::fmt;
use std::num::NonZeroU32;
use std::time::Duration;

use aes::Aes128;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeEncrypt, KeyIvInit};
use chrono::{DateTime, SecondsFormat, Utc};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hmac, pbkdf2};
use serde_json::{Value, json};

use crate::client::echo;
use crate::identity::{ANDROID_DEVICE_TYPE, Account};
use crate::{Error, Result};

const APP_NAME: &str = "com.audible.application";
const APP_VERSION: &str = "2090263407";
const SOFTWARE_VERSION: &str = "130050002";
const DEVICE_MODEL: &str = "sdk_gphone64_x86_64";
const OS_VERSION: &str = r"google\/raven\/raven:14\/UPB5.230623.003\/10615560:user\/release-keys";
const OS_VERSION_NUMBER: &str = "34";
const FRC_DEVICE_NAME: &str = r"ranchu\/Google\/sdk_gphone64_x86_64";
const DEVICE_NAME: &str =
    "%FIRST_NAME%%FIRST_NAME_POSSESSIVE_STRING%%DUPE_STRATEGY_1ST%Audible for Android";
const REGISTER_TIMEOUT: Duration = Duration::from_secs(30);
const PROFILE_TIMEOUT: Duration = Duration::from_secs(10);
const NO_CODE: &str = "That address doesn't contain a sign-in code. Copy the whole address of the page Amazon showed after signing in.";
const WRONG_PAGE: &str = "That address is not the page Amazon shows after signing in. Copy the address of the page that opened after you signed in.";

struct Marketplace {
    name: &'static str,
    country: &'static str,
    domain: &'static str,
    id: &'static str,
    language: &'static str,
}

const MARKETPLACES: [Marketplace; 11] = [
    Marketplace {
        name: "us",
        country: "us",
        domain: "com",
        id: "AF2M0KC94RCEA",
        language: "en-US",
    },
    Marketplace {
        name: "uk",
        country: "uk",
        domain: "co.uk",
        id: "A2I9A3Q2GNFNGQ",
        language: "en-GB",
    },
    Marketplace {
        name: "germany",
        country: "de",
        domain: "de",
        id: "AN7V1F1VY261K",
        language: "de-DE",
    },
    Marketplace {
        name: "france",
        country: "fr",
        domain: "fr",
        id: "A2728XDNODOQ8T",
        language: "fr-FR",
    },
    Marketplace {
        name: "canada",
        country: "ca",
        domain: "ca",
        id: "A2CQZ5RBY40XE",
        language: "en-CA",
    },
    Marketplace {
        name: "australia",
        country: "au",
        domain: "com.au",
        id: "AN7EY7DTAW63G",
        language: "en-AU",
    },
    Marketplace {
        name: "italy",
        country: "it",
        domain: "it",
        id: "A2N7FU2W2BU2ZC",
        language: "it-IT",
    },
    Marketplace {
        name: "spain",
        country: "es",
        domain: "es",
        id: "ALMIKO4SZCSAR",
        language: "es-ES",
    },
    Marketplace {
        name: "india",
        country: "in",
        domain: "in",
        id: "AJO3FBRUE6J4S",
        language: "en-IN",
    },
    Marketplace {
        name: "japan",
        country: "jp",
        domain: "co.jp",
        id: "A1QAP3MOU4173J",
        language: "ja-JP",
    },
    Marketplace {
        name: "brazil",
        country: "br",
        domain: "com.br",
        id: "A10J1VAYUDTYRN",
        language: "pt-BR",
    },
];

#[derive(Clone)]
pub struct Pending {
    market: &'static Marketplace,
    serial: String,
    verifier: String,
}

impl fmt::Debug for Pending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pending")
            .field("locale", &self.market.name)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, PartialEq)]
pub struct Registration {
    pub entry: Value,
    pub name: String,
}

impl fmt::Debug for Registration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registration")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Error::Account("could not create a secure random number".into()))?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()))
}

impl Pending {
    pub fn new(locale: &str) -> Result<Self> {
        let market = MARKETPLACES
            .iter()
            .find(|m| m.name == locale)
            .ok_or_else(|| Error::Account("Pick one of the Audible marketplaces.".into()))?;
        Ok(Self {
            market,
            serial: hex(&random::<10>()?),
            verifier: URL_SAFE_NO_PAD.encode(random::<32>()?),
        })
    }

    pub fn locale(&self) -> &'static str {
        self.market.name
    }

    fn client_id(&self) -> String {
        hex(format!("{}#{ANDROID_DEVICE_TYPE}", self.serial).as_bytes())
    }

    pub fn landing(&self) -> String {
        format!("https://www.audible.{}/ap/maplanding", self.market.domain)
    }

    pub fn url(&self) -> String {
        let m = self.market;
        let params = [
            ("openid.pape.max_auth_age", "0".to_string()),
            (
                "openid.identity",
                "http://specs.openid.net/auth/2.0/identifier_select".into(),
            ),
            ("accountStatusPolicy", "P1".into()),
            ("marketPlaceId", m.id.into()),
            (
                "pageId",
                format!("amzn_audible_android_aui_v2_dark_{}", m.country),
            ),
            ("openid.return_to", self.landing()),
            (
                "openid.assoc_handle",
                format!("amzn_audible_android_aui_{}", m.country),
            ),
            ("openid.oa2.response_type", "code".into()),
            ("openid.mode", "checkid_setup".into()),
            (
                "openid.ns.pape",
                "http://specs.openid.net/extensions/pape/1.0".into(),
            ),
            ("openid.oa2.code_challenge_method", "S256".into()),
            (
                "openid.ns.oa2",
                "http://www.amazon.com/ap/ext/oauth/2".into(),
            ),
            ("openid.oa2.code_challenge", challenge(&self.verifier)),
            ("openid.oa2.scope", "device_auth_access".into()),
            (
                "openid.claimed_id",
                "http://specs.openid.net/auth/2.0/identifier_select".into(),
            ),
            (
                "openid.oa2.client_id",
                format!("device:{}", self.client_id()),
            ),
            ("openid.ns", "http://specs.openid.net/auth/2.0".into()),
            ("disableLoginPrepopulate", "1".into()),
        ];
        let mut url = reqwest::Url::parse(&format!("https://www.amazon.{}/ap/signin", m.domain))
            .expect("the sign-in address is valid");
        url.query_pairs_mut().extend_pairs(params);
        url.into()
    }

    pub fn authorization_code(&self, redirect: &str) -> Result<String> {
        let text = redirect
            .trim()
            .trim_matches(|c| matches!(c, '"' | '\'' | '<' | '>'));
        if text.is_empty() {
            return Err(Error::Account(NO_CODE.into()));
        }
        let url = if text.contains("://") {
            reqwest::Url::parse(text)
        } else if !text.contains('/') {
            return Err(Error::Account(NO_CODE.into()));
        } else {
            reqwest::Url::parse(&format!("https://{text}"))
        }
        .map_err(|_| Error::Account(NO_CODE.into()))?;
        let landing = reqwest::Url::parse(&self.landing()).expect("the landing address is valid");
        if url.scheme() != "https"
            || url.host_str() != landing.host_str()
            || url.port().is_some()
            || url.path() != landing.path()
        {
            return Err(Error::Account(WRONG_PAGE.into()));
        }
        url.query_pairs()
            .find(|(key, value)| key == "openid.oa2.authorization_code" && !value.trim().is_empty())
            .map(|(_, value)| value.trim().to_string())
            .ok_or_else(|| Error::Account(NO_CODE.into()))
    }

    pub fn register_url(&self) -> String {
        format!("https://api.amazon.{}", self.market.domain)
    }

    fn frc(&self) -> Result<String> {
        let info = json!({
            "ApplicationName": APP_NAME,
            "ApplicationVersion": APP_VERSION,
            "DeviceOSVersion": OS_VERSION,
            "DeviceName": FRC_DEVICE_NAME,
            "ScreenWidthPixels": "1080",
            "ThirdPartyDeviceId": self.serial,
            "FirstPartyDeviceId": self.serial,
            "ScreenHeightPixels": "2400",
            "DeviceLanguage": self.market.language,
            "TimeZone": "00:00",
            "Carrier": "T-Mobile",
            "IpAddress": "0.0.0.0",
        });
        encode_frc(&self.serial, info.to_string().as_bytes(), random::<16>()?)
    }

    fn body(&self, code: &str) -> Result<Value> {
        let m = self.market;
        Ok(json!({
            "requested_token_type": ["bearer", "mac_dms", "store_authentication_cookie", "website_cookies"],
            "cookies": {"domain": format!("www.amazon.{}", m.domain), "website_cookies": []},
            "user_context_map": {"frc": self.frc()?},
            "registration_data": {
                "domain": "DeviceLegacy",
                "device_type": ANDROID_DEVICE_TYPE,
                "device_serial": self.serial,
                "app_name": APP_NAME,
                "app_version": APP_VERSION,
                "device_model": DEVICE_MODEL,
                "os_version": OS_VERSION,
                "software_version": SOFTWARE_VERSION,
                "device_name": DEVICE_NAME,
            },
            "auth_data": {
                "authorization_code": code,
                "code_verifier": self.verifier,
                "code_algorithm": "SHA-256",
                "client_domain": "DeviceLegacy",
                "client_id": self.client_id(),
                "use_global_authentication": "true",
            },
            "requested_extensions": ["device_info", "customer_info"],
            "device_metadata": {
                "device_os_family": "android",
                "device_type": ANDROID_DEVICE_TYPE,
                "device_serial": self.serial,
                "manufacturer": "Google",
                "model": DEVICE_MODEL,
                "os_version": OS_VERSION_NUMBER,
                "product": DEVICE_MODEL,
            },
        }))
    }
}

fn derive(password: &str, salt: &[u8]) -> [u8; 16] {
    let mut key = [0u8; 16];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA1,
        NonZeroU32::new(1000).expect("nonzero"),
        salt,
        password.as_bytes(),
        &mut key,
    );
    key
}

fn encode_frc(serial: &str, json: &[u8], iv: [u8; 16]) -> Result<String> {
    use std::io::Write;
    let fail = || Error::Account("could not prepare the sign-in data".into());
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gzip.write_all(json).map_err(Error::Io)?;
    let compressed = gzip.finish().map_err(Error::Io)?;
    let mut data = compressed.clone();
    data.resize(compressed.len() + 16, 0);
    let sealed =
        cbc::Encryptor::<Aes128>::new_from_slices(&derive(serial, b"AES/CBC/PKCS7Padding"), &iv)
            .map_err(|_| fail())?
            .encrypt_padded::<Pkcs7>(&mut data, compressed.len())
            .map_err(|_| fail())?
            .to_vec();
    let mut signed = iv.to_vec();
    signed.extend_from_slice(&sealed);
    let mac = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, &derive(serial, b"HmacSHA256")),
        &signed,
    );
    let mut out = vec![0u8];
    out.extend_from_slice(&mac.as_ref()[..8]);
    out.extend_from_slice(&signed);
    Ok(STANDARD.encode(out))
}

fn field<'a>(node: &'a Value, path: &str) -> Result<&'a str> {
    let mut at = node;
    for part in path.split('.') {
        at = &at[part];
    }
    at.as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::BadResponse(format!("the answer has no {path}")))
}

pub fn parse_registration(
    pending: &Pending,
    body: &Value,
    now: DateTime<Utc>,
) -> Result<Registration> {
    let done = &body["response"]["success"];
    if !done.is_object() {
        return Err(Error::BadResponse("the answer has no success".into()));
    }
    let tokens = &done["tokens"];
    let info = &done["extensions"]["device_info"];
    let customer = &done["extensions"]["customer_info"];
    let adp = field(tokens, "mac_dms.adp_token")?;
    let key = field(tokens, "mac_dms.device_private_key")?;
    let access = field(tokens, "bearer.access_token")?;
    let refresh = field(tokens, "bearer.refresh_token")?;
    let user = field(customer, "user_id")?;
    let lifetime = match &tokens["bearer"]["expires_in"] {
        Value::String(s) => s.parse().ok(),
        other => other.as_i64(),
    }
    .unwrap_or(3600)
    .clamp(0, 31_536_000);
    let expires =
        (now + chrono::Duration::seconds(lifetime)).to_rfc3339_opts(SecondsFormat::Secs, true);
    let cookies: Vec<Value> = tokens["website_cookies"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|c| {
                    Some(json!({"Key": c["Name"].as_str()?, "Value": c["Value"].as_str()?.replace('"', "")}))
                })
                .collect()
        })
        .unwrap_or_default();
    let device = |name: &str, fallback: &str| {
        info[name]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)
            .to_string()
    };
    let name = ["name", "given_name"]
        .iter()
        .filter_map(|k| customer[*k].as_str())
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("Audible")
        .to_string();
    let entry = json!({
        "AccountId": user,
        "AccountName": name,
        "DecryptKey": "",
        "LibraryScan": true,
        "IdentityTokens": {
            "LocaleName": pending.market.name,
            "ExistingAccessToken": {"TokenValue": access, "Expires": expires},
            "PrivateKey": {"Value": key},
            "AdpToken": {"Value": adp},
            "RefreshToken": {"Value": refresh},
            "DeviceSerialNumber": device("device_serial_number", &pending.serial),
            "DeviceType": device("device_type", ANDROID_DEVICE_TYPE),
            "AmazonAccountId": user,
            "DeviceName": device("device_name", "Audible for Android"),
            "StoreAuthenticationCookie": tokens["store_authentication_cookie"]["cookie"],
            "Cookies": cookies,
        },
    });
    Ok(Registration { entry, name })
}

fn refusal(status: u16, body: &str) -> Error {
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = [
        &parsed["response"]["error"]["message"],
        &parsed["error"]["message"],
        &parsed["message"],
    ]
    .into_iter()
    .find_map(|m| m.as_str().filter(|s| !s.is_empty()))
    .map(echo);
    Error::Account(match message {
        Some(message) => format!("Amazon refused the sign-in: {message}"),
        None => format!("Amazon refused the sign-in (status {status}). Start again."),
    })
}

pub async fn register(pending: &Pending, code: &str) -> Result<Registration> {
    register_at(&pending.register_url(), pending, code).await
}

pub async fn register_at(base: &str, pending: &Pending, code: &str) -> Result<Registration> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REGISTER_TIMEOUT)
        .build()?;
    let unreachable = |_| {
        Error::Unavailable("Could not reach Amazon. Check the connection and try again.".into())
    };
    let response = client
        .post(format!("{base}/auth/register"))
        .json(&pending.body(code)?)
        .send()
        .await
        .map_err(unreachable)?;
    let status = response.status();
    let text = response.text().await.map_err(unreachable)?;
    if !status.is_success() {
        return Err(refusal(status.as_u16(), &text));
    }
    let body: Value = serde_json::from_str(&text)
        .map_err(|_| Error::BadResponse("the answer is not JSON".into()))?;
    parse_registration(pending, &body, Utc::now())
}

fn profile_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(PROFILE_TIMEOUT)
        .build()?)
}

async fn profile_email(base: &str, access: &str) -> Option<String> {
    let response = profile_client()
        .ok()?
        .get(format!("{base}/user/profile"))
        .bearer_auth(access)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let profile: Value = serde_json::from_str(&response.text().await.ok()?).ok()?;
    profile["email"]
        .as_str()
        .map(str::trim)
        .filter(|email| email.contains('@') && email.len() <= 254)
        .map(str::to_string)
}

async fn fresh_access(base: &str, refresh: &str) -> Option<String> {
    let response = profile_client()
        .ok()?
        .post(format!("{base}/auth/token"))
        .json(&json!({
            "app_name": APP_NAME,
            "app_version": APP_VERSION,
            "source_token": refresh,
            "source_token_type": "refresh_token",
            "requested_token_type": "access_token",
        }))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let answer: Value = serde_json::from_str(&response.text().await.ok()?).ok()?;
    answer["access_token"].as_str().map(str::to_string)
}

impl Registration {
    pub async fn add_email(&mut self, base: &str) {
        let access = self.entry["IdentityTokens"]["ExistingAccessToken"]["TokenValue"]
            .as_str()
            .unwrap_or_default();
        if let Some(email) = profile_email(base, access).await {
            self.entry["Email"] = email.into();
        }
    }
}

pub async fn fetch_email(account: &Account) -> Option<String> {
    let domain = account.domain?;
    fetch_email_at(&format!("https://api.amazon.{domain}"), account).await
}

async fn fetch_email_at(base: &str, account: &Account) -> Option<String> {
    let access = fresh_access(base, account.refresh_token.as_deref()?).await?;
    profile_email(base, &access).await
}

pub fn merge_accounts(existing: &str, entry: &Value) -> Result<String> {
    let text = existing.trim_start_matches('\u{feff}');
    let mut root: Value = if text.trim().is_empty() {
        json!({"Accounts": []})
    } else {
        serde_json::from_str(text)?
    };
    let object = root
        .as_object_mut()
        .ok_or_else(|| Error::Account("the file has no accounts".into()))?;
    let list = object
        .entry("Accounts")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| Error::Account("the file has no accounts".into()))?;
    let amazon = entry["IdentityTokens"]["AmazonAccountId"]
        .as_str()
        .filter(|s| !s.is_empty());
    let same = |a: &Value| {
        a["IdentityTokens"]["LocaleName"] == entry["IdentityTokens"]["LocaleName"]
            && (a["AccountId"] == entry["AccountId"]
                || amazon
                    .is_some_and(|id| a["IdentityTokens"]["AmazonAccountId"].as_str() == Some(id)))
    };
    match list.iter().position(same) {
        Some(at) => list[at] = entry.clone(),
        None => list.push(entry.clone()),
    }
    Ok(serde_json::to_string_pretty(&root)?)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use cbc::cipher::block_padding::Pkcs7;
    use cbc::cipher::{BlockModeDecrypt, KeyIvInit};

    use super::*;
    use crate::identity::parse_libation;
    use crate::testserver::{reply, reply_json, serve};

    fn pending(locale: &str) -> Pending {
        Pending::new(locale).unwrap()
    }

    fn query(url: &str) -> Vec<(String, String)> {
        reqwest::Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect()
    }

    fn get<'a>(pairs: &'a [(String, String)], key: &str) -> &'a str {
        pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap()
    }

    fn success() -> Value {
        json!({"response": {"success": {
            "tokens": {
                "bearer": {"access_token": "Atna|TESTACCESS", "refresh_token": "Atnr|TESTREFRESH", "expires_in": "3600"},
                "mac_dms": {"adp_token": "{enc:TEST}{key:KEY}{iv:IV}{name:QURQVG9rZW5FbmNyeXB0aW9uS2V5}{serial:MQ==}",
                            "device_private_key": "-----BEGIN RSA PRIVATE KEY-----\nTESTKEY\n-----END RSA PRIVATE KEY-----\n"},
                "store_authentication_cookie": {"cookie": "TESTSTORECOOKIE"},
                "website_cookies": [{"Name": "session-id", "Value": "\"123-456\""}, {"Name": "x-main", "Value": "TESTMAIN"}]
            },
            "extensions": {
                "device_info": {"device_name": "Test's Audible for Android", "device_serial_number": "0123456789abcdef0123", "device_type": "A10KISP2GWF0E4"},
                "customer_info": {"account_pool": "Amazon", "user_id": "amzn1.account.TESTCUSTOMER", "name": "Test Reader", "given_name": "Test"}
            }
        }}, "request_id": "test"})
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-01-02T03:04:05Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn the_sign_in_address_carries_a_correct_pkce_challenge() {
        let mut p = pending("germany");
        p.verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into();
        p.serial = "0123456789abcdef0123".into();
        let url = p.url();
        assert!(url.starts_with("https://www.amazon.de/ap/signin?"), "{url}");
        let q = query(&url);
        assert_eq!(
            get(&q, "openid.oa2.code_challenge"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(get(&q, "openid.oa2.code_challenge_method"), "S256");
        assert_eq!(get(&q, "openid.oa2.response_type"), "code");
        assert_eq!(get(&q, "openid.oa2.scope"), "device_auth_access");
        assert_eq!(get(&q, "openid.mode"), "checkid_setup");
        assert_eq!(
            get(&q, "openid.return_to"),
            "https://www.audible.de/ap/maplanding"
        );
        assert_eq!(
            get(&q, "openid.assoc_handle"),
            "amzn_audible_android_aui_de"
        );
        assert_eq!(get(&q, "pageId"), "amzn_audible_android_aui_v2_dark_de");
        assert_eq!(get(&q, "marketPlaceId"), "AN7V1F1VY261K");
        assert_eq!(get(&q, "openid.ns"), "http://specs.openid.net/auth/2.0");
        assert_eq!(
            get(&q, "openid.ns.oa2"),
            "http://www.amazon.com/ap/ext/oauth/2"
        );
        assert_eq!(
            get(&q, "openid.claimed_id"),
            "http://specs.openid.net/auth/2.0/identifier_select"
        );
        assert_eq!(
            get(&q, "openid.identity"),
            "http://specs.openid.net/auth/2.0/identifier_select"
        );
        let client = get(&q, "openid.oa2.client_id")
            .strip_prefix("device:")
            .unwrap();
        assert_eq!(client, hex(b"0123456789abcdef0123#A10KISP2GWF0E4"));
        assert_eq!(p.landing(), "https://www.audible.de/ap/maplanding");
    }

    #[test]
    fn every_marketplace_is_known_to_the_account_reader() {
        for m in &MARKETPLACES {
            assert_eq!(
                crate::identity::domain_for(m.name),
                Some(m.domain),
                "{}",
                m.name
            );
            let p = pending(m.name);
            assert!(p.url().contains(&format!("amazon.{}/ap/signin", m.domain)));
            assert_eq!(p.register_url(), format!("https://api.amazon.{}", m.domain));
        }
        for bad in ["", "mars", "pre-amazon - us", "US", "com"] {
            assert!(Pending::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_fresh_login_has_a_valid_verifier_and_serial() {
        let p = pending("us");
        assert_eq!(p.verifier.len(), 43);
        assert!(
            p.verifier
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_eq!(p.serial.len(), 20);
        assert!(p.serial.bytes().all(|b| b.is_ascii_hexdigit()));
        let other = pending("us");
        assert_ne!(p.verifier, other.verifier);
        assert_ne!(p.serial, other.serial);
        assert!(!format!("{p:?}").contains(&p.verifier));
    }

    #[test]
    fn finds_the_code_on_the_landing_address() {
        let p = pending("us");
        let good = "https://www.audible.com/ap/maplanding?openid.assoc_handle=x&openid.oa2.authorization_code=ABC123xyz&openid.mode=id_res";
        assert_eq!(p.authorization_code(good).unwrap(), "ABC123xyz");
        assert_eq!(
            p.authorization_code(&format!("  \n{good}\t ")).unwrap(),
            "ABC123xyz"
        );
        assert_eq!(
            p.authorization_code(&format!("\"{good}\"")).unwrap(),
            "ABC123xyz"
        );
        assert_eq!(
            p.authorization_code(
                "www.audible.com/ap/maplanding?openid.oa2.authorization_code=a%2Bb"
            )
            .unwrap(),
            "a+b"
        );
    }

    #[test]
    fn refuses_addresses_that_are_not_the_landing_page() {
        let p = pending("us");
        let no_code = |text: &str| matches!(p.authorization_code(text), Err(Error::Account(m)) if m.contains("doesn't contain a sign-in code"));
        assert!(no_code(
            "https://www.audible.com/ap/maplanding?openid.mode=id_res"
        ));
        assert!(no_code(
            "https://www.audible.com/ap/maplanding?openid.oa2.authorization_code="
        ));
        assert!(no_code(
            "https://www.audible.com/ap/maplanding?openid.oa2.authorization_code=%20"
        ));
        assert!(no_code(""));
        assert!(no_code("   "));
        assert!(no_code("not a web address at all"));
        assert!(no_code("nonsense"));
        assert!(no_code("ABC123"));
        let wrong = |text: &str| matches!(p.authorization_code(text), Err(Error::Account(m)) if m.contains("not the page Amazon shows"));
        let code = "openid.oa2.authorization_code=ABC";
        assert!(wrong(&format!(
            "https://www.amazon.com/ap/maplanding?{code}"
        )));
        assert!(wrong(&format!("https://evil.example/ap/maplanding?{code}")));
        assert!(wrong(&format!(
            "https://www.audible.com.evil.example/ap/maplanding?{code}"
        )));
        assert!(wrong(&format!(
            "https://www.audible.de/ap/maplanding?{code}"
        )));
        assert!(wrong(&format!(
            "http://www.audible.com/ap/maplanding?{code}"
        )));
        assert!(wrong(&format!("https://www.audible.com/ap/signin?{code}")));
        assert!(wrong(&format!(
            "https://www.audible.com:8443/ap/maplanding?{code}"
        )));
        assert!(wrong(&format!(
            "https://www.audible.com@evil.example/ap/maplanding?{code}"
        )));
    }

    #[test]
    fn reads_a_registration_answer_into_a_libation_entry() {
        let p = pending("us");
        let registration = parse_registration(&p, &success(), now()).unwrap();
        assert_eq!(registration.name, "Test Reader");
        let tokens = &registration.entry["IdentityTokens"];
        assert_eq!(
            tokens["ExistingAccessToken"]["Expires"],
            "2026-01-02T04:04:05Z"
        );
        assert_eq!(tokens["RefreshToken"]["Value"], "Atnr|TESTREFRESH");
        assert_eq!(tokens["StoreAuthenticationCookie"], "TESTSTORECOOKIE");
        assert_eq!(
            tokens["Cookies"][0],
            json!({"Key": "session-id", "Value": "123-456"})
        );
        assert_eq!(
            registration.entry["AccountId"],
            "amzn1.account.TESTCUSTOMER"
        );

        let text = merge_accounts("", &registration.entry).unwrap();
        let accounts = parse_libation(&text).unwrap();
        assert_eq!(accounts.len(), 1);
        let a = &accounts[0];
        assert_eq!(
            (
                a.name.as_str(),
                a.locale.as_str(),
                a.domain,
                a.problem.as_ref()
            ),
            ("Test Reader", "us", Some("com"), None)
        );
        assert_eq!(
            a.device().unwrap(),
            [
                "A10KISP2GWF0E4",
                "0123456789abcdef0123",
                "amzn1.account.TESTCUSTOMER"
            ]
        );
        assert!(!a.obsolete_registration());
        assert!(!format!("{a:?}").contains("TESTKEY"));
    }

    #[test]
    fn an_incomplete_registration_answer_is_refused() {
        let p = pending("us");
        for path in [
            "/response/success/tokens/mac_dms/adp_token",
            "/response/success/tokens/mac_dms/device_private_key",
            "/response/success/tokens/bearer/refresh_token",
            "/response/success/tokens/bearer/access_token",
            "/response/success/extensions/customer_info/user_id",
            "/response/success/extensions",
            "/response/success/tokens",
            "/response/success",
        ] {
            let mut body = success();
            let (parent, last) = path.rsplit_once('/').unwrap();
            body.pointer_mut(parent)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(last);
            let result = parse_registration(&p, &body, now());
            assert!(
                matches!(result, Err(Error::BadResponse(_))),
                "{path}: {result:?}"
            );
        }
        assert!(parse_registration(&p, &json!({}), now()).is_err());
    }

    #[test]
    fn a_name_free_answer_still_registers() {
        let p = pending("us");
        let mut body = success();
        let customer = body
            .pointer_mut("/response/success/extensions/customer_info")
            .unwrap();
        customer.as_object_mut().unwrap().remove("name");
        customer.as_object_mut().unwrap().remove("given_name");
        body["response"]["success"]["extensions"]["device_info"] = json!({});
        body["response"]["success"]["tokens"]
            .as_object_mut()
            .unwrap()
            .remove("website_cookies");
        let r = parse_registration(&p, &body, now()).unwrap();
        assert_eq!(r.name, "Audible");
        assert_eq!(r.entry["IdentityTokens"]["DeviceSerialNumber"], p.serial);
        assert_eq!(r.entry["IdentityTokens"]["Cookies"], json!([]));
    }

    fn entry(id: &str, locale: &str, marker: &str) -> Value {
        json!({"AccountId": id, "AccountName": marker, "IdentityTokens": {"LocaleName": locale}})
    }

    #[tokio::test]
    async fn the_email_comes_from_the_amazon_profile() {
        let server = serve(|_, request, stream| match request.target.as_str() {
            "/auth/token" => reply_json(stream, "200 OK", &json!({"access_token": "Atna|FRESH"})),
            _ => reply_json(stream, "200 OK", &json!({"email": "reader@example.com"})),
        });
        let mut registered = parse_registration(&pending("us"), &success(), now()).unwrap();
        let read = |entry: &Value| {
            parse_libation(&merge_accounts("", entry).unwrap())
                .unwrap()
                .remove(0)
        };
        let account = read(&registered.entry);
        assert_eq!(account.email, None);
        assert_eq!(
            fetch_email_at(&server.base, &account).await.as_deref(),
            Some("reader@example.com")
        );
        assert_eq!(
            server.requests()[1].header("authorization"),
            Some("Bearer Atna|FRESH")
        );

        registered.add_email(&server.base).await;
        let named = read(&registered.entry);
        assert_eq!(named.email.as_deref(), Some("reader@example.com"));
        assert_eq!(
            (named.key.as_str(), named.name.as_str()),
            (account.key.as_str(), "Test Reader")
        );
        assert!(!format!("{named:?}").contains("reader@"));

        let text = merge_accounts(
            "",
            &json!({"AccountId": "a", "AccountName": "A", "IdentityTokens": {"LocaleName": "us"}}),
        )
        .unwrap();
        let key = parse_libation(&text).unwrap()[0].key.clone();
        let saved = crate::set_email(&text, &key, "reader@example.com")
            .unwrap()
            .unwrap();
        assert_eq!(
            parse_libation(&saved).unwrap()[0].email.as_deref(),
            Some("reader@example.com")
        );
    }

    #[test]
    fn merging_replaces_the_same_account_and_keeps_the_others() {
        let existing = json!({"Accounts": [entry("a", "us", "old"), entry("a", "uk", "other market"), entry("b", "us", "other person")], "Extra": 7}).to_string();
        let merged = merge_accounts(&existing, &entry("a", "us", "new")).unwrap();
        let root: Value = serde_json::from_str(&merged).unwrap();
        let names: Vec<&str> = root["Accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["AccountName"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["new", "other market", "other person"]);
        assert_eq!(root["Extra"], 7);

        let added = merge_accounts(&merged, &entry("c", "us", "third")).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&added).unwrap()["Accounts"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
    }

    #[test]
    fn merging_matches_an_imported_account_by_its_amazon_id() {
        let imported = |id: &str, locale: &str, marker: &str| json!({"AccountId": id, "AccountName": marker, "IdentityTokens": {"LocaleName": locale, "AmazonAccountId": "amzn1.account.X"}});
        let existing = json!({"Accounts": [imported("me@example.com", "us", "old"), imported("me@example.com", "uk", "other market")]}).to_string();
        let merged = merge_accounts(&existing, &imported("amzn1.account.X", "us", "new")).unwrap();
        let root: Value = serde_json::from_str(&merged).unwrap();
        let names: Vec<&str> = root["Accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["AccountName"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["new", "other market"]);

        let blank = json!({"AccountId": "x", "IdentityTokens": {"LocaleName": "us", "AmazonAccountId": ""}});
        let existing = json!({"Accounts": [{"AccountId": "y", "IdentityTokens": {"LocaleName": "us", "AmazonAccountId": ""}}]}).to_string();
        let merged = merge_accounts(&existing, &blank).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&merged).unwrap()["Accounts"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn merging_starts_a_file_and_refuses_to_clobber_a_broken_one() {
        let fresh = merge_accounts("", &entry("a", "us", "x")).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&fresh).unwrap()["Accounts"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let bom = format!("\u{feff}{}", json!({"Accounts": []}));
        assert!(merge_accounts(&bom, &entry("a", "us", "x")).is_ok());
        assert!(merge_accounts("{}", &entry("a", "us", "x")).is_ok());
        for bad in ["not json", "[]", r#"{"Accounts": 3}"#] {
            assert!(
                merge_accounts(bad, &entry("a", "us", "x")).is_err(),
                "{bad}"
            );
        }
    }

    fn open_frc(serial: &str, encoded: &str) -> String {
        let bytes = STANDARD.decode(encoded).unwrap();
        assert_eq!(bytes[0], 0);
        let (sig, iv, data) = (&bytes[1..9], &bytes[9..25], &bytes[25..]);
        let mut signed = iv.to_vec();
        signed.extend_from_slice(data);
        let mac = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, &derive(serial, b"HmacSHA256")),
            &signed,
        );
        assert_eq!(&mac.as_ref()[..8], sig);
        let mut buf = data.to_vec();
        let plain =
            cbc::Decryptor::<Aes128>::new_from_slices(&derive(serial, b"AES/CBC/PKCS7Padding"), iv)
                .unwrap()
                .decrypt_padded::<Pkcs7>(&mut buf)
                .unwrap();
        let mut text = String::new();
        flate2::read::GzDecoder::new(plain)
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    #[test]
    fn the_device_data_cookie_round_trips() {
        let p = pending("france");
        let text = open_frc(&p.serial, &p.frc().unwrap());
        let info: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(info["ThirdPartyDeviceId"], p.serial);
        assert_eq!(info["DeviceLanguage"], "fr-FR");
        assert_eq!(info["ApplicationName"], "com.audible.application");
    }

    #[tokio::test]
    async fn registers_against_the_server() {
        let reply_body = success();
        let server = serve(move |_, _, stream| reply_json(stream, "200 OK", &reply_body));
        let p = pending("us");
        let r = register_at(&server.base, &p, "CODE-1").await.unwrap();
        assert_eq!(r.name, "Test Reader");
        let seen = server.requests();
        assert_eq!(seen.len(), 1);
        assert_eq!(
            (seen[0].method.as_str(), seen[0].target.as_str()),
            ("POST", "/auth/register")
        );
        assert!(
            seen[0]
                .header("content-type")
                .unwrap()
                .starts_with("application/json")
        );
        let body: Value = serde_json::from_str(&seen[0].body).unwrap();
        let auth = &body["auth_data"];
        assert_eq!(auth["authorization_code"], "CODE-1");
        assert_eq!(auth["code_verifier"], p.verifier);
        assert_eq!(auth["code_algorithm"], "SHA-256");
        assert_eq!(auth["client_id"], p.client_id());
        let data = &body["registration_data"];
        assert_eq!(data["device_type"], "A10KISP2GWF0E4");
        assert_eq!(data["device_serial"], p.serial);
        assert_eq!(
            body["requested_token_type"],
            json!([
                "bearer",
                "mac_dms",
                "store_authentication_cookie",
                "website_cookies"
            ])
        );
        assert_eq!(
            body["requested_extensions"],
            json!(["device_info", "customer_info"])
        );
        assert_eq!(body["device_metadata"]["device_serial"], p.serial);
        open_frc(&p.serial, body["user_context_map"]["frc"].as_str().unwrap());
    }

    #[tokio::test]
    async fn amazons_refusal_is_explained() {
        let p = pending("us");
        let server = serve(|_, _, stream| {
            let body = json!({"response": {"error": {"code": "InvalidInput", "message": "Authorization code is invalid"}}});
            reply_json(stream, "400 Bad Request", &body);
        });
        let message = register_at(&server.base, &p, "x")
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(
            message,
            "Amazon refused the sign-in: Authorization code is invalid"
        );
        let server = serve(|_, _, stream| {
            reply(
                stream,
                "500 Internal Server Error",
                &[],
                b"<html>oops</html>",
            )
        });
        let message = register_at(&server.base, &p, "x")
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(
            message,
            "Amazon refused the sign-in (status 500). Start again."
        );
        let server = serve(|_, _, stream| reply(stream, "200 OK", &[], b"not json"));
        assert!(matches!(
            register_at(&server.base, &p, "x").await,
            Err(Error::BadResponse(_))
        ));
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let down = register_at(&base, &p, "x").await.unwrap_err();
        assert!(matches!(down, Error::Unavailable(_)), "{down:?}");
    }

    #[tokio::test]
    async fn a_redirect_from_the_registration_host_is_not_followed() {
        let elsewhere = serve(|_, _, stream| reply(stream, "200 OK", &[], b"credentials welcome"));
        let target = format!("{}/steal", elsewhere.base);
        let server = serve(move |_, _, stream| {
            reply(
                stream,
                "302 Found",
                &[("Location", target.clone())],
                b"moved",
            )
        });
        assert!(
            register_at(&server.base, &pending("us"), "x")
                .await
                .is_err()
        );
        assert!(elsewhere.requests().is_empty());
    }
}
