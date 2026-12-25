use std::fmt;

use aes::Aes128;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cbc::Decryptor;
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use crate::client::{echo, http, redact_ids, secure, text};
use crate::identity::Account;
use crate::sign::{Signer, signature_headers};
use crate::{Error, Result};

const NO_AUDIO: &str = "Audible did not provide a downloadable audio file for this title. A pre-order looks like this, and so does an older title that Audible only delivers in its legacy AAX format, which Shelfmark does not support.";
const WIDEVINE_ONLY: &str = "Audible only offers this title in a protected streaming format (Widevine) that Shelfmark cannot download.";
const SIGN_IN_REJECTED: &str = "Audible did not accept the saved sign-in. Sign in again in Libation, then import the account again.";
const WRONG_DEVICE: &str = "Shelfmark could not unlock the download key. The device details saved by Libation do not match this sign-in. Sign in again in Libation, then import the account again.";
const OLD_REGISTRATION: &str = " This Libation sign-in uses an older device registration that Audible may refuse for downloads. Remove the account in Libation and add it again to register a new device.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    High,
    Normal,
}

impl Quality {
    fn name(self) -> &'static str {
        match self {
            Quality::High => "High",
            Quality::Normal => "Normal",
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum Drm {
    Adrm { key: [u8; 16], iv: [u8; 16] },
    None,
}

impl fmt::Debug for Drm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Drm::Adrm { .. } => f.write_str("Adrm { key: <hidden>, iv: <hidden> }"),
            Drm::None => f.write_str("None"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start_ms: u64,
    pub length_ms: u64,
}

#[derive(Clone, PartialEq)]
pub struct License {
    pub asin: String,
    pub url: String,
    pub drm: Drm,
    pub chapters: Vec<Chapter>,
    pub runtime_ms: u64,
    pub size: Option<u64>,
    pub format: Option<String>,
    pub pdf_url: Option<String>,
    pub metadata: Value,
}

impl fmt::Debug for License {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("License")
            .field("asin", &self.asin)
            .field("drm", &self.drm)
            .field("chapters", &self.chapters.len())
            .field("runtime_ms", &self.runtime_ms)
            .field("size", &self.size)
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn request_body(quality: Quality) -> String {
    json!({
        "supported_media_features": {
            "drm_types": ["Adrm", "Mpeg"],
            "codecs": ["mp4a.40.2"],
            "chapter_titles_type": "Tree",
            "previews": false,
            "catalog_samples": false,
        },
        "spatial": false,
        "consumption_type": "Download",
        "tenant_id": "Audible",
        "quality": quality.name(),
        "response_groups": "last_position_heard,pdf_url,content_reference,chapter_info",
    })
    .to_string()
}

fn collect_chapters(list: &Value, out: &mut Vec<Chapter>) {
    for c in list.as_array().into_iter().flatten() {
        out.push(Chapter {
            title: text(c, "title").unwrap_or_default(),
            start_ms: number(&c["start_offset_ms"])
                .or_else(|| number(&c["start_offset_sec"]).map(|s| s.saturating_mul(1000)))
                .unwrap_or(0),
            length_ms: number(&c["length_ms"]).unwrap_or(0),
        });
        collect_chapters(&c["chapters"], out);
    }
}

fn read_chapters(info: &Value) -> (Vec<Chapter>, u64) {
    let mut chapters = Vec::new();
    collect_chapters(&info["chapters"], &mut chapters);
    chapters.sort_by_key(|c| c.start_ms);
    let runtime_ms = number(&info["runtime_length_ms"])
        .or_else(|| number(&info["runtime_length_sec"]).map(|s| s.saturating_mul(1000)))
        .unwrap_or(0);
    (chapters, runtime_ms)
}

fn hex16(s: Option<&str>) -> Option<[u8; 16]> {
    let s = s?;
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (byte, pair) in out.iter_mut().zip(s.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

fn voucher_secret(account: &Account, asin: &str) -> Result<([u8; 16], [u8; 16])> {
    let [device_type, serial, customer] = account.device()?;
    let hash = digest(
        &SHA256,
        format!("{device_type}{serial}{customer}{asin}").as_bytes(),
    );
    let (key, iv) = hash.as_ref().split_at(16);
    Ok((key.try_into().unwrap(), iv.try_into().unwrap()))
}

fn unlock(account: &Account, asin: &str, sealed: &str) -> Result<Drm> {
    let unreadable = || Error::BadResponse("the download key could not be read".into());
    let (key, iv) = voucher_secret(account, asin)?;
    let mut data = STANDARD
        .decode(sealed.split_whitespace().collect::<String>())
        .map_err(|_| unreadable())?;
    let plain = Decryptor::<Aes128>::new_from_slices(&key, &iv)
        .map_err(|_| unreadable())?
        .decrypt_padded::<NoPadding>(&mut data)
        .map_err(|_| unreadable())?;
    let end = plain.iter().position(|b| *b == 0).unwrap_or(plain.len());
    let voucher: Value =
        serde_json::from_slice(&plain[..end]).map_err(|_| Error::Account(WRONG_DEVICE.into()))?;
    match (
        hex16(voucher["key"].as_str()),
        hex16(voucher["iv"].as_str()),
    ) {
        (Some(key), Some(iv)) => Ok(Drm::Adrm { key, iv }),
        _ => Err(Error::BadResponse(
            "the download key has a format Shelfmark does not support".into(),
        )),
    }
}

fn read_drm(account: &Account, asin: &str, license: &Value) -> Result<Drm> {
    match license["drm_type"]
        .as_str()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        None | Some("adrm") => match license["license_response"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            Some(sealed) => unlock(account, asin, sealed),
            None => Err(Error::BadResponse(
                "the licence carries no download key".into(),
            )),
        },
        Some("mpeg") => Ok(Drm::None),
        Some("widevine") => Err(Error::Unavailable(WIDEVINE_ONLY.into())),
        Some(other) => Err(Error::BadResponse(format!(
            "unknown protection type {other}"
        ))),
    }
}

fn denied(account: &Account, reason: Option<String>) -> Error {
    let mut message = "Audible refused the download for this title.".to_string();
    if let Some(reason) = reason {
        message.push_str(&format!(" Audible says: {reason}"));
    }
    if account.obsolete_registration() {
        message.push_str(OLD_REGISTRATION);
    }
    Error::Denied(message)
}

fn throttled(account: &Account) -> Error {
    let mut message = "Audible is limiting downloads for this account right now. Wait a day or two before downloading more.".to_string();
    if account.obsolete_registration() {
        message.push_str(OLD_REGISTRATION);
    }
    Error::Throttled(message)
}

fn denial(account: &Account, license: &Value) -> Error {
    let reasons: Vec<&Value> = license["license_denial_reasons"]
        .as_array()
        .map(|list| list.iter().collect())
        .unwrap_or_default();
    if reasons
        .iter()
        .any(|r| r["rejectionReason"].as_str() == Some("CustomerThrottled"))
    {
        return throttled(account);
    }
    let reason = ["Ownership", "AYCL", "Membership", "Client"]
        .iter()
        .find_map(|kind| {
            let reason = reasons
                .iter()
                .find(|r| r["validationType"].as_str() == Some(kind))?;
            let message = text(reason, "message")?;
            Some(format!("{kind}: {}", redact_ids(&message)))
        });
    denied(account, reason)
}

pub fn parse_license(account: &Account, asin: &str, body: &Value) -> Result<License> {
    if let Some(message) = body["message"].as_str() {
        return Err(Error::BadResponse(echo(message)));
    }
    let license = &body["content_license"];
    if !license.is_object() {
        return Err(Error::BadResponse("the answer holds no licence".into()));
    }
    match license["status_code"]
        .as_str()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("granted") => {}
        Some("denied") => return Err(denial(account, license)),
        Some(other) => {
            return Err(Error::BadResponse(format!(
                "unknown licence status {other}"
            )));
        }
        None => return Err(Error::BadResponse("the licence has no status".into())),
    }
    let mut metadata = license["content_metadata"].clone();
    let Some(url) = text(&metadata["content_url"], "offline_url") else {
        return Err(Error::BadResponse(
            "the licence has no download link".into(),
        ));
    };
    if !secure(&url) {
        return Err(Error::BadResponse(
            "the download link is not a secure address".into(),
        ));
    }
    let licensed_asin = text(license, "asin").unwrap_or_else(|| asin.to_string());
    let drm = read_drm(account, &licensed_asin, license)?;
    let (chapters, runtime_ms) = read_chapters(&metadata["chapter_info"]);
    let reference = &metadata["content_reference"];
    let size = number(&reference["content_size_in_bytes"]).filter(|n| *n > 0);
    let format = text(reference, "content_format").or_else(|| text(reference, "codec"));
    if let Some(fields) = metadata.as_object_mut() {
        fields.remove("content_url");
    }
    Ok(License {
        asin: asin.to_string(),
        url,
        drm,
        chapters,
        runtime_ms,
        size,
        format,
        pdf_url: text(license, "pdf_url").filter(|url| secure(url)),
        metadata,
    })
}

fn api_error(account: &Account, status: u16, body: &str) -> Error {
    let json: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = text(&json, "message").unwrap_or_default();
    if status == 401
        || message
            .to_lowercase()
            .contains("could not be authenticated")
    {
        return Error::Account(SIGN_IN_REJECTED.into());
    }
    if message.contains("acr:null") {
        let widevine = json["error_code"].as_str() == Some("000307");
        return Error::Unavailable(if widevine { WIDEVINE_ONLY } else { NO_AUDIO }.into());
    }
    match status {
        403 => denied(
            account,
            Some(echo(&message)).filter(|reason| !reason.is_empty()),
        ),
        429 => throttled(account),
        _ => Error::Api {
            status,
            message: echo(if message.is_empty() { body } else { &message }),
        },
    }
}

fn reference_key(reference: &Value) -> Vec<String> {
    [
        "acr",
        "asin",
        "codec",
        "content_format",
        "content_size_in_bytes",
        "file_version",
        "marketplace",
        "sku",
        "tempo",
        "version",
    ]
    .iter()
    .map(|field| match &reference[*field] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    })
    .collect()
}

fn apply_metadata(license: &mut License, body: &Value) {
    let fresh = &body["content_metadata"];
    let reference = &license.metadata["content_reference"];
    if !reference.is_object()
        || reference_key(&fresh["content_reference"]) != reference_key(reference)
    {
        return;
    }
    let (chapters, runtime_ms) = read_chapters(&fresh["chapter_info"]);
    if chapters.is_empty() {
        return;
    }
    license.chapters = chapters;
    license.runtime_ms = runtime_ms;
    license.metadata["chapter_info"] = fresh["chapter_info"].clone();
}

async fn fetch_metadata(
    client: &reqwest::Client,
    base: &str,
    asin: &str,
    license: &License,
) -> Option<Value> {
    let reference = &license.metadata["content_reference"];
    let drm = match license.drm {
        Drm::Adrm { .. } => "Adrm",
        Drm::None => "Mpeg",
    };
    let mut query = vec![
        (
            "response_groups",
            "chapter_info,content_reference".to_string(),
        ),
        ("chapter_titles_type", "Tree".to_string()),
        ("acr", text(reference, "acr")?),
        ("drm_type", drm.to_string()),
    ];
    if let Some(version) = number(&reference["file_version"]) {
        query.push(("file_version", version.to_string()));
    }
    let response = client
        .get(format!(
            "{base}/1.0/content/{}/metadata",
            asin.to_uppercase()
        ))
        .header("Accept", "application/json")
        .query(&query)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json().await.ok()
}

async fn request_at(
    base: &str,
    signer: &Signer,
    account: &Account,
    asin: &str,
    quality: Quality,
) -> Result<License> {
    if asin.is_empty() || !asin.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::Unavailable(format!(
            "{asin:?} is not an Audible title id"
        )));
    }
    let path = format!("/1.0/content/{asin}/licenserequest");
    let body = request_body(quality);
    let client = http()?;
    let mut request = client
        .post(format!("{base}{path}"))
        .header("Accept", "application/json")
        .header("Content-Type", "application/json; charset=utf-8");
    for (name, value) in signature_headers(signer, "POST", &path, &body)? {
        request = request.header(name, value);
    }
    let response = request.body(body).send().await?;
    let status = response.status();
    let answer = response.text().await?;
    if !status.is_success() {
        return Err(api_error(account, status.as_u16(), &answer));
    }
    let json: Value = serde_json::from_str(&answer)
        .map_err(|_| Error::BadResponse("the answer was not JSON".into()))?;
    let mut license = parse_license(account, asin, &json)?;
    if let Some(fresh) = fetch_metadata(&client, base, asin, &license).await {
        apply_metadata(&mut license, &fresh);
    }
    Ok(license)
}

pub async fn request_license(account: &Account, asin: &str, quality: Quality) -> Result<License> {
    let (domain, signer) = account.session()?;
    request_at(
        &format!("https://api.audible.{domain}"),
        &signer,
        account,
        asin,
        quality,
    )
    .await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use cbc::cipher::BlockModeEncrypt;
    use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaKeyPair, UnparsedPublicKey};

    use super::*;
    use crate::identity::parse_libation;
    use crate::testserver::{reply, reply_json, serve};

    const ASIN: &str = "B01GSIZ5AC";
    const SERIAL: &str = "0123456789ABCDEF0123";
    const CUSTOMER: &str = "A1TESTCUSTOMER0001";
    const OPENSSL_SEALED: &str = "5fwARtvZ6H5uQH90G3KBlh6m0UVFeqWvPHfcm8UUU6K7MxcNt231F5c4H9qgS0CI5Qqwr3B7JsEfI+wIyrUj5XG5lkBMOvFmSIjRD6uAN4IWb6PDek6svSq64nsKozHQw8KiR6ZEcb7clUxzJoXL3fR7+Ai9gK1EoS68InugZIkNXJOTl5M51ppbRiJ7OPe5/LazPJN7RXOAuC08aJYRN5nsu8w/fJH6F/3Q9C52I0TVmUrcwu3wB9GM4xMj+mKPjugiqeHwj0s/h+PYy7mUyQGazdZbAo6PMpjYh1WZeVCRH9ANahOoNAYGOLDCh8Et8In305DYTkSFF6drXHO9BBxtTSI8y7hR1lOC/mbvlRCX0kTxEowLMwoDfKLqKLgG";
    const KEY: [u8; 16] = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    const IV: [u8; 16] = [
        0xff, 0xee, 0xdd, 0xcc, 0xbb, 0xaa, 0x99, 0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11,
        0x00,
    ];

    fn pem() -> String {
        format!(
            "-----BEGIN RSA {0}-----\n{1}\n-----END RSA {0}-----\n",
            "PRIVATE KEY",
            include_str!("../tests/test_key.txt").trim()
        )
    }

    fn account_with(device: Value) -> Account {
        let mut tokens = json!({
            "LocaleName": "us",
            "AdpToken": {"Value": "{enc:token}"},
            "PrivateKey": {"Value": pem()},
        });
        tokens
            .as_object_mut()
            .unwrap()
            .extend(device.as_object().unwrap().clone());
        let file = json!({"Accounts": [{"AccountId": "a@example.com", "AccountName": "Test", "IdentityTokens": tokens}]});
        parse_libation(&file.to_string()).unwrap().remove(0)
    }

    fn account() -> Account {
        account_with(json!({
            "DeviceType": "A10KISP2GWF0E4",
            "DeviceSerialNumber": SERIAL,
            "AmazonAccountId": CUSTOMER,
        }))
    }

    fn seal(account: &Account, asin: &str, plain: &[u8]) -> String {
        let (key, iv) = voucher_secret(account, asin).unwrap();
        let mut data = plain.to_vec();
        data.resize(plain.len().div_ceil(16) * 16, 0);
        let len = data.len();
        cbc::Encryptor::<Aes128>::new_from_slices(&key, &iv)
            .unwrap()
            .encrypt_padded::<NoPadding>(&mut data, len)
            .unwrap();
        STANDARD.encode(&data)
    }

    fn chapter_tree() -> Value {
        json!({
            "brandIntroDurationMs": 2043,
            "brandOutroDurationMs": 5063,
            "chapters": [
                {"length_ms": 10000, "start_offset_ms": 0, "start_offset_sec": 0, "title": "Opening Credits"},
                {"length_ms": 2000, "start_offset_ms": 10000, "start_offset_sec": 10, "title": "Book 1",
                 "chapters": [
                    {"length_ms": 2000, "start_offset_ms": 12000, "start_offset_sec": 12, "title": "Part 1",
                     "chapters": [
                        {"length_ms": 86000, "start_offset_ms": 14000, "start_offset_sec": 14, "title": "Chapter 1"},
                        {"length_ms": 100000, "start_offset_ms": 100000, "start_offset_sec": 100, "title": "Chapter 2"}
                     ]}
                 ]},
                {"length_ms": 20000, "start_offset_ms": 200000, "start_offset_sec": 200, "title": "End Credits"}
            ],
            "is_accurate": true,
            "runtime_length_ms": 220000,
            "runtime_length_sec": 220
        })
    }

    fn reference() -> Value {
        json!({
            "acr": "CR!ABCDEF123456",
            "asin": ASIN,
            "codec": "mp4a.40.2",
            "content_format": "AAX_44_128",
            "content_size_in_bytes": 172046560,
            "file_version": "9876",
            "marketplace": "AF2M0KC94RCEA",
            "sku": "BK_TEST_000001",
            "tempo": "1.0",
            "version": "24049239"
        })
    }

    fn granted(drm_type: &str, sealed: Option<String>) -> Value {
        let mut license = json!({
            "access_expiry_date": "2027-01-01T00:00:00Z",
            "acr": "CR!ABCDEF123456",
            "asin": ASIN,
            "content_metadata": {
                "chapter_info": chapter_tree(),
                "content_reference": reference(),
                "content_url": {"offline_url": "https://cds.example.test/download/B01GSIZ5AC.aaxc?token=secret"},
                "last_position_heard": {"last_updated": "2026-01-01T00:00:00Z", "position_ms": 0, "status": "DoesNotExist"}
            },
            "drm_type": drm_type,
            "license_id": "00000000-0000-0000-0000-000000000001",
            "message": "Successfully retrieved license",
            "pdf_url": "https://cds.example.test/pdf/B01GSIZ5AC.pdf",
            "refresh_date": "2026-12-01T00:00:00Z",
            "removal_date": "2027-01-01T00:00:00Z",
            "request_id": "REQ",
            "requires_ad_supported_playback": false,
            "status_code": "Granted",
            "voucher_id": "V1"
        });
        if let Some(sealed) = sealed {
            license["license_response"] = sealed.into();
        }
        json!({"content_license": license, "response_groups": ["chapter_info", "content_reference"]})
    }

    fn denied_body(reasons: Value) -> Value {
        json!({"content_license": {"asin": ASIN, "status_code": "Denied", "license_denial_reasons": reasons}})
    }

    #[test]
    fn derives_the_voucher_key_like_the_reference() {
        let (key, iv) = voucher_secret(&account(), ASIN).unwrap();
        let expected = "83e6167547841d580bd2ce73eb61fe369ed27334acd981fbda034678f59af743";
        let hex: String = key.iter().chain(&iv).map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, expected);
    }

    #[test]
    fn opens_a_voucher_sealed_by_openssl() {
        let body = granted("Adrm", Some(OPENSSL_SEALED.into()));
        let license = parse_license(&account(), ASIN, &body).unwrap();
        assert_eq!(license.drm, Drm::Adrm { key: KEY, iv: IV });
    }

    #[test]
    fn opens_a_voucher_in_a_round_trip() {
        let account = account();
        let plain = br#"{"key":"00112233445566778899AABBCCDDEEFF","iv":"ffeeddccbbaa99887766554433221100"}"#;
        let body = granted("Adrm", Some(seal(&account, ASIN, plain)));
        let license = parse_license(&account, ASIN, &body).unwrap();
        assert_eq!(license.drm, Drm::Adrm { key: KEY, iv: IV });
        let wrapped = format!("  {}\n{} ", &OPENSSL_SEALED[..100], &OPENSSL_SEALED[100..]);
        let body = granted("Adrm", Some(wrapped));
        assert_eq!(
            parse_license(&account, ASIN, &body).unwrap().drm,
            Drm::Adrm { key: KEY, iv: IV }
        );
    }

    #[test]
    fn a_voucher_for_another_device_is_refused_clearly() {
        let other = account_with(json!({
            "DeviceType": "A10KISP2GWF0E4",
            "DeviceSerialNumber": "FFFFFFFFFFFFFFFFFFFF",
            "AmazonAccountId": CUSTOMER,
        }));
        let body = granted("Adrm", Some(OPENSSL_SEALED.into()));
        let error = parse_license(&other, ASIN, &body).unwrap_err();
        assert!(
            matches!(&error, Error::Account(m) if m.contains("Sign in again in Libation")),
            "{error}"
        );
        let body = granted("Adrm", Some("%%%not base64%%%".into()));
        assert!(matches!(
            parse_license(&account(), ASIN, &body),
            Err(Error::BadResponse(_))
        ));
        let body = granted("Adrm", Some(STANDARD.encode([1u8; 20])));
        assert!(matches!(
            parse_license(&account(), ASIN, &body),
            Err(Error::BadResponse(_))
        ));
        let body = granted("Adrm", None);
        assert!(matches!(
            parse_license(&account(), ASIN, &body),
            Err(Error::BadResponse(_))
        ));
    }

    #[test]
    fn keys_of_an_unsupported_shape_are_refused() {
        let account = account();
        for plain in [
            r#"{"key":"c0ffee00"}"#,
            r#"{"key":"00112233445566778899aabbccddeeff"}"#,
            r#"{"key":"zz112233445566778899aabbccddeeff","iv":"ffeeddccbbaa99887766554433221100"}"#,
        ] {
            let body = granted("Adrm", Some(seal(&account, ASIN, plain.as_bytes())));
            assert!(
                matches!(
                    parse_license(&account, ASIN, &body),
                    Err(Error::BadResponse(_))
                ),
                "{plain}"
            );
        }
    }

    #[test]
    fn missing_device_details_stop_only_protected_downloads() {
        let bare = account_with(json!({}));
        assert!(bare.problem.is_none());
        let body = granted("Adrm", Some(OPENSSL_SEALED.into()));
        let error = parse_license(&bare, ASIN, &body).unwrap_err();
        assert!(
            matches!(&error, Error::Account(m) if m.contains("device serial number")),
            "{error}"
        );
        assert!(parse_license(&bare, ASIN, &granted("Mpeg", None)).is_ok());
    }

    #[test]
    fn reads_a_full_protected_licence() {
        let body = granted("Adrm", Some(OPENSSL_SEALED.into()));
        let license = parse_license(&account(), ASIN, &body).unwrap();
        assert_eq!(license.asin, ASIN);
        assert_eq!(
            license.url,
            "https://cds.example.test/download/B01GSIZ5AC.aaxc?token=secret"
        );
        assert_eq!(license.runtime_ms, 220_000);
        assert_eq!(license.size, Some(172_046_560));
        assert_eq!(license.format.as_deref(), Some("AAX_44_128"));
        assert_eq!(
            license.pdf_url.as_deref(),
            Some("https://cds.example.test/pdf/B01GSIZ5AC.pdf")
        );
        let titles: Vec<&str> = license.chapters.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Opening Credits",
                "Book 1",
                "Part 1",
                "Chapter 1",
                "Chapter 2",
                "End Credits"
            ]
        );
        assert_eq!(
            license.chapters[3],
            Chapter {
                title: "Chapter 1".into(),
                start_ms: 14_000,
                length_ms: 86_000
            }
        );
        assert!(
            license
                .chapters
                .windows(2)
                .all(|w| w[0].start_ms <= w[1].start_ms)
        );
        assert_eq!(
            license.metadata["content_reference"]["acr"],
            "CR!ABCDEF123456"
        );
        assert_eq!(
            license.metadata["chapter_info"]["brandIntroDurationMs"],
            2043
        );
        assert!(license.metadata["content_url"].is_null());
        assert_eq!(
            license.metadata["last_position_heard"]["status"],
            "DoesNotExist"
        );
    }

    #[test]
    fn reads_an_unprotected_licence_with_odd_shapes() {
        let mut body = granted("Mpeg", None);
        let meta = &mut body["content_license"]["content_metadata"];
        meta["chapter_info"] = json!({
            "chapters": [
                {"length_ms": "5000", "start_offset_sec": 5, "title": "  Two  "},
                {"length_ms": 5000, "start_offset_ms": 0, "title": "One"}
            ],
            "runtime_length_sec": 10
        });
        meta["content_reference"] = json!({"codec": "mp3", "content_size_in_bytes": 0});
        body["content_license"]
            .as_object_mut()
            .unwrap()
            .remove("pdf_url");
        let license = parse_license(&account(), ASIN, &body).unwrap();
        assert_eq!(license.drm, Drm::None);
        assert_eq!(license.runtime_ms, 10_000);
        assert_eq!(license.size, None);
        assert_eq!(license.format.as_deref(), Some("mp3"));
        assert_eq!(license.pdf_url, None);
        assert_eq!(
            license.chapters,
            [
                Chapter {
                    title: "One".into(),
                    start_ms: 0,
                    length_ms: 5000
                },
                Chapter {
                    title: "Two".into(),
                    start_ms: 5000,
                    length_ms: 5000
                },
            ]
        );
        let mut bare = granted("Mpeg", None);
        bare["content_license"]["content_metadata"]
            .as_object_mut()
            .unwrap()
            .retain(|k, _| k == "content_url");
        let license = parse_license(&account(), ASIN, &bare).unwrap();
        assert!(license.chapters.is_empty() && license.runtime_ms == 0 && license.format.is_none());
    }

    #[test]
    fn refuses_licences_it_cannot_use() {
        let account = account();
        let widevine = granted("Widevine", Some("https://example.test/manifest.mpd".into()));
        assert!(
            matches!(parse_license(&account, ASIN, &widevine), Err(Error::Unavailable(m)) if m.contains("Widevine"))
        );
        let odd = granted("Magic", None);
        assert!(matches!(
            parse_license(&account, ASIN, &odd),
            Err(Error::BadResponse(_))
        ));
        let mut no_url = granted("Mpeg", None);
        no_url["content_license"]["content_metadata"]["content_url"] = json!({});
        assert!(matches!(
            parse_license(&account, ASIN, &no_url),
            Err(Error::BadResponse(_))
        ));
        let mut status = granted("Mpeg", None);
        status["content_license"]["status_code"] = "Pending".into();
        assert!(matches!(
            parse_license(&account, ASIN, &status),
            Err(Error::BadResponse(_))
        ));
        status["content_license"]
            .as_object_mut()
            .unwrap()
            .remove("status_code");
        assert!(matches!(
            parse_license(&account, ASIN, &status),
            Err(Error::BadResponse(_))
        ));
        let message = json!({"message": "Something went wrong", "content_license": null});
        assert!(
            matches!(parse_license(&account, ASIN, &message), Err(Error::BadResponse(m)) if m.contains("went wrong"))
        );
        assert!(matches!(
            parse_license(&account, ASIN, &json!({})),
            Err(Error::BadResponse(_))
        ));
    }

    #[test]
    fn explains_denied_licences() {
        let account = account();
        let ownership = denied_body(json!([
            {"validationType": "Membership", "rejectionReason": "RequesterEligibility", "message": "Customer is not part of any plans"},
            {"validationType": "Ownership", "rejectionReason": "RequesterEligibility",
             "message": "Ownership: No Ownership information returned for customer [A2ABCDEFGHIJKL] and for asin [B002V5B8OY]."},
        ]));
        let error = parse_license(&account, ASIN, &ownership).unwrap_err();
        let Error::Denied(message) = &error else {
            panic!("{error:?}")
        };
        assert!(message.starts_with("Audible refused the download for this title."));
        assert!(message.contains("Ownership: Ownership: No Ownership information"));
        assert!(message.contains("[##############]") && !message.contains("A2ABCDEFGHIJKL"));
        assert!(message.contains("[B002V5B8OY]"));
        assert!(!message.contains("older device registration"));

        let nothing = denied_body(json!(null));
        assert!(
            matches!(parse_license(&account, ASIN, &nothing), Err(Error::Denied(m)) if !m.contains("Audible says"))
        );

        let throttled = denied_body(
            json!([{"validationType": "Client", "rejectionReason": "CustomerThrottled", "message": "x"}]),
        );
        assert!(
            matches!(parse_license(&account, ASIN, &throttled), Err(Error::Throttled(m)) if m.contains("limiting downloads"))
        );

        let old = account_with(
            json!({"DeviceType": "A2CZJZGLK2JJVM", "DeviceSerialNumber": SERIAL, "AmazonAccountId": CUSTOMER}),
        );
        assert!(
            matches!(parse_license(&old, ASIN, &throttled), Err(Error::Throttled(m)) if m.contains("older device registration"))
        );
        assert!(
            matches!(parse_license(&old, ASIN, &ownership), Err(Error::Denied(m)) if m.contains("older device registration"))
        );
    }

    #[test]
    fn maps_http_failures_to_actionable_errors() {
        let account = account();
        let preorder = r#"{"message":"Unable to retrieve asset details from Sable(ACRInfos), for marketplaceId:AF2M0KC94RCEA, asin:B0H956N76W, acr:null, skuLite:OR_ORIG_003592, version:LATEST"}"#;
        let widevine = r#"{"error_code":"000307","message":"Unable to retrieve asset details from Sable(AssetInfos), for marketplaceId:AF2M0KC94RCEA, asin:B08XDZCH78, acr:null, skuLite:BK_ACX0_239890, version:LATEST"}"#;
        assert!(
            matches!(api_error(&account, 404, preorder), Error::Unavailable(m) if m.contains("legacy AAX"))
        );
        assert!(
            matches!(api_error(&account, 404, widevine), Error::Unavailable(m) if m.contains("Widevine"))
        );
        assert!(
            matches!(api_error(&account, 403, "{}"), Error::Denied(m) if m.contains("refused the download"))
        );
        assert!(matches!(api_error(&account, 403, ""), Error::Denied(_)));
        assert!(matches!(
            api_error(&account, 429, "{}"),
            Error::Throttled(_)
        ));
        assert!(
            matches!(api_error(&account, 401, "{}"), Error::Account(m) if m.contains("Sign in again"))
        );
        let unauthenticated = r#"{"message":"Request could not be authenticated"}"#;
        assert!(matches!(
            api_error(&account, 403, unauthenticated),
            Error::Account(_)
        ));
        let whoops = r#"{"message":"Whoops! Looks like something went wrong."}"#;
        assert!(
            matches!(api_error(&account, 500, whoops), Error::Api { status: 500, message } if message.starts_with("Whoops"))
        );
        assert!(matches!(
            api_error(&account, 502, "<html>bad gateway</html>"),
            Error::Api { status: 502, .. }
        ));
    }

    #[test]
    fn refusals_keep_a_redacted_reason_and_echoed_text_is_redacted() {
        let account = account();
        let body = r#"{"message":"No access for customer [A2ABCDEFGHIJKL] to asin [B002V5B8OY]"}"#;
        let Error::Denied(shown) = api_error(&account, 403, body) else {
            panic!("expected a refusal")
        };
        assert!(shown.starts_with("Audible refused the download for this title."));
        assert!(shown.contains(
            "Audible says: No access for customer [##############] to asin [B002V5B8OY]"
        ));
        assert!(!shown.contains("A2ABCDEFGHIJKL"));
        let Error::Api {
            status: 500,
            message,
        } = api_error(&account, 500, body)
        else {
            panic!("expected an api error")
        };
        assert!(message.contains("[##############]") && !message.contains("A2ABCDEFGHIJKL"));
        let page = "<html>customer [A2ABCDEFGHIJKL] was refused</html>";
        let Error::Api { message, .. } = api_error(&account, 502, page) else {
            panic!("expected an api error")
        };
        assert!(!message.contains("A2ABCDEFGHIJKL"), "{message}");
        let edge = format!(r#"{{"message":"{} [A2ABCDEFGHIJKL]"}}"#, "x".repeat(190));
        let Error::Api { message, .. } = api_error(&account, 500, &edge) else {
            panic!("expected an api error")
        };
        assert!(
            message.chars().count() <= 200 && !message.contains("A2AB"),
            "{message}"
        );
        let Error::Denied(long) = api_error(&account, 403, &edge) else {
            panic!("expected a refusal")
        };
        assert!(
            !long.contains("A2AB") && long.chars().count() < 400,
            "{long}"
        );
        let page =
            json!({"message": "Something broke for [A2ABCDEFGHIJKL]", "content_license": null});
        let Err(Error::BadResponse(message)) = parse_license(&account, ASIN, &page) else {
            panic!("expected a bad response")
        };
        assert!(!message.contains("A2ABCDEFGHIJKL"), "{message}");
    }

    #[test]
    fn huge_numbers_from_the_server_do_not_overflow() {
        let mut body = granted("Mpeg", None);
        body["content_license"]["content_metadata"]["chapter_info"] = json!({
            "chapters": [{"length_ms": 5, "start_offset_sec": u64::MAX / 2, "title": "Far away"}],
            "runtime_length_sec": u64::MAX
        });
        let license = parse_license(&account(), ASIN, &body).unwrap();
        assert_eq!(license.runtime_ms, u64::MAX);
        assert_eq!(license.chapters[0].start_ms, u64::MAX);
    }

    #[test]
    fn links_that_are_not_https_are_not_used() {
        let mut body = granted("Mpeg", None);
        body["content_license"]["content_metadata"]["content_url"]["offline_url"] =
            "http://cds.example.test/download/B01GSIZ5AC.aaxc".into();
        let error = parse_license(&account(), ASIN, &body).unwrap_err();
        assert!(matches!(error, Error::BadResponse(_)), "{error:?}");
        let mut body = granted("Mpeg", None);
        body["content_license"]["pdf_url"] = "http://cds.example.test/pdf/B01GSIZ5AC.pdf".into();
        let license = parse_license(&account(), ASIN, &body).unwrap();
        assert!(license.url.starts_with("https://") && license.pdf_url.is_none());
    }

    #[tokio::test]
    async fn a_redirect_from_the_api_is_an_error_and_is_not_followed() {
        let account = account();
        let elsewhere = serve(|_, _, stream| reply(stream, "200 OK", &[], b"{}"));
        let target = format!("{}/steal", elsewhere.base);
        let server = serve(move |_, _, stream| {
            reply(
                stream,
                "307 Temporary Redirect",
                &[("Location", target.clone())],
                b"moved",
            )
        });
        let (_, signer) = account.session().unwrap();
        let error = request_at(&server.base, &signer, &account, ASIN, Quality::High)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Api { status: 307, .. }), "{error:?}");
        assert_eq!(server.requests().len(), 1);
        assert!(elsewhere.requests().is_empty());
    }

    #[test]
    fn hides_customer_ids_in_messages() {
        assert_eq!(
            redact_ids("for customer [A2ABCDEFGHIJKL] ok"),
            "for customer [##############] ok"
        );
        assert_eq!(
            redact_ids("asin [B002V5B8OY] and [A12] and [Ashort]"),
            "asin [B002V5B8OY] and [A12] and [Ashort]"
        );
        assert_eq!(
            redact_ids("[A2ABCDEFGHIJKL][A3ZYXWVUTSRQPO]"),
            "[##############][##############]"
        );
        assert_eq!(redact_ids("a [A tail"), "a [A tail");
    }

    #[test]
    fn debug_output_hides_keys_and_links() {
        let body = granted("Adrm", Some(OPENSSL_SEALED.into()));
        let license = parse_license(&account(), ASIN, &body).unwrap();
        let shown = format!("{license:?} {:?}", license.drm);
        assert!(!shown.contains("token=secret"));
        for pattern in [
            "[0, 17, 34",
            "[255, 238, 221",
            "00112233",
            "ffeeddcc",
            "FFEEDDCC",
        ] {
            assert!(!shown.contains(pattern), "{shown}");
        }
        assert!(shown.contains("hidden"));
    }

    #[test]
    fn sends_the_request_libation_sends() {
        let body: Value = serde_json::from_str(&request_body(Quality::Normal)).unwrap();
        assert_eq!(
            body,
            json!({
                "supported_media_features": {
                    "drm_types": ["Adrm", "Mpeg"],
                    "codecs": ["mp4a.40.2"],
                    "chapter_titles_type": "Tree",
                    "previews": false,
                    "catalog_samples": false
                },
                "spatial": false,
                "consumption_type": "Download",
                "tenant_id": "Audible",
                "quality": "Normal",
                "response_groups": "last_position_heard,pdf_url,content_reference,chapter_info"
            })
        );
        assert_eq!(Quality::default(), Quality::High);
        assert!(request_body(Quality::High).contains(r#""quality":"High""#));
    }

    #[test]
    fn takes_corrected_chapters_only_for_the_same_file() {
        let body = granted("Mpeg", None);
        let mut license = parse_license(&account(), ASIN, &body).unwrap();
        let fresh = json!({"content_metadata": {
            "chapter_info": {"chapters": [{"length_ms": 7000, "start_offset_ms": 0, "title": "Fixed"}], "runtime_length_ms": 7000},
            "content_reference": reference()
        }});
        let mut other = fresh.clone();
        other["content_metadata"]["content_reference"]["version"] = "999".into();
        apply_metadata(&mut license, &other);
        assert_eq!(license.chapters.len(), 6);
        let mut empty = fresh.clone();
        empty["content_metadata"]["chapter_info"]["chapters"] = json!([]);
        apply_metadata(&mut license, &empty);
        assert_eq!(license.chapters.len(), 6);
        let mut numeric = fresh.clone();
        numeric["content_metadata"]["content_reference"]["file_version"] = 9876.into();
        numeric["content_metadata"]["content_reference"]["content_size_in_bytes"] =
            "172046560".into();
        apply_metadata(&mut license, &numeric);
        assert_eq!(
            license.chapters,
            [Chapter {
                title: "Fixed".into(),
                start_ms: 0,
                length_ms: 7000
            }]
        );
        assert_eq!(license.runtime_ms, 7000);
        assert_eq!(
            license.metadata["chapter_info"]["chapters"][0]["title"],
            "Fixed"
        );
    }

    fn verify_signature(request: &crate::testserver::Request) {
        let der = STANDARD
            .decode(
                include_str!("../tests/test_key.txt")
                    .split_whitespace()
                    .collect::<String>(),
            )
            .unwrap();
        let key = RsaKeyPair::from_der(&der).unwrap();
        let signature = request.header("x-adp-signature").unwrap();
        let (sig, timestamp) = signature.split_once(':').unwrap();
        let message = format!(
            "POST\n{}\n{timestamp}\n{}\n{{enc:token}}",
            request.target, request.body
        );
        UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key.public().as_ref())
            .verify(message.as_bytes(), &STANDARD.decode(sig).unwrap())
            .expect("signature must cover method, path, timestamp, body and token");
        assert_eq!(request.header("x-adp-token"), Some("{enc:token}"));
        assert_eq!(request.header("x-adp-alg"), Some("SHA256withRSA:1.0"));
    }

    #[tokio::test]
    async fn requests_a_signed_licence_and_corrects_its_chapters() {
        let account = account();
        let body = granted("Adrm", Some(OPENSSL_SEALED.into()));
        let corrected = json!({"content_metadata": {
            "chapter_info": {"chapters": [{"length_ms": 220000, "start_offset_ms": 0, "title": "Whole book"}], "runtime_length_ms": 220000},
            "content_reference": reference()
        }});
        let server = serve(move |_, request, stream| {
            if request.method == "POST" {
                reply_json(stream, "200 OK", &body);
            } else {
                reply_json(stream, "200 OK", &corrected);
            }
        });
        let (_, signer) = account.session().unwrap();
        let license = request_at(&server.base, &signer, &account, ASIN, Quality::Normal)
            .await
            .unwrap();
        assert_eq!(license.drm, Drm::Adrm { key: KEY, iv: IV });
        assert_eq!(license.chapters.len(), 1);
        assert_eq!(license.chapters[0].title, "Whole book");

        let seen = server.requests();
        assert_eq!(seen.len(), 2);
        let post = &seen[0];
        assert_eq!(
            (post.method.as_str(), post.target.as_str()),
            ("POST", "/1.0/content/B01GSIZ5AC/licenserequest")
        );
        assert_eq!(
            post.header("content-type"),
            Some("application/json; charset=utf-8")
        );
        let sent: Value = serde_json::from_str(&post.body).unwrap();
        assert_eq!(sent["quality"], "Normal");
        assert_eq!(
            sent["supported_media_features"]["drm_types"],
            json!(["Adrm", "Mpeg"])
        );
        verify_signature(post);

        let get = &seen[1];
        assert_eq!(get.method, "GET");
        assert!(
            get.target.starts_with("/1.0/content/B01GSIZ5AC/metadata?"),
            "{}",
            get.target
        );
        for part in [
            "chapter_titles_type=Tree",
            "drm_type=Adrm",
            "file_version=9876",
            "acr=CR%21ABCDEF123456",
        ] {
            assert!(get.target.contains(part), "{} lacks {part}", get.target);
        }
        assert!(get.header("x-adp-signature").is_none());
    }

    #[tokio::test]
    async fn keeps_licence_chapters_when_the_metadata_lookup_fails() {
        let account = account();
        let body = granted("Mpeg", None);
        let server = serve(move |_, request, stream| {
            if request.method == "POST" {
                reply_json(stream, "200 OK", &body);
            } else {
                reply(stream, "500 Internal Server Error", &[], b"oops");
            }
        });
        let (_, signer) = account.session().unwrap();
        let license = request_at(&server.base, &signer, &account, ASIN, Quality::High)
            .await
            .unwrap();
        assert_eq!(license.drm, Drm::None);
        assert_eq!(license.chapters.len(), 6);
        assert_eq!(server.requests().len(), 2);
    }

    #[tokio::test]
    async fn reports_refusals_from_the_server() {
        let account = account();
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let server = serve(move |n, _, stream| {
            counter.fetch_add(1, Ordering::SeqCst);
            match n {
                0 => reply_json(stream, "403 Forbidden", &json!({})),
                1 => reply_json(
                    stream,
                    "404 Not Found",
                    &json!({"message": "Unable to retrieve asset details, acr:null"}),
                ),
                _ => reply(stream, "200 OK", &[], b"<html>login</html>"),
            }
        });
        let (_, signer) = account.session().unwrap();
        let go = || request_at(&server.base, &signer, &account, ASIN, Quality::High);
        assert!(matches!(go().await, Err(Error::Denied(_))));
        assert!(matches!(go().await, Err(Error::Unavailable(_))));
        assert!(matches!(go().await, Err(Error::BadResponse(_))));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        for bad in ["", "B0/../x", "B0 1", "B0?x=1"] {
            let error = request_at(&server.base, &signer, &account, bad, Quality::High)
                .await
                .unwrap_err();
            assert!(matches!(error, Error::Unavailable(_)), "{bad}");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn refuses_unusable_accounts_before_any_request() {
        let mut account = account();
        account.problem = Some("Libation stores this sign-in encrypted".into());
        let error = request_license(&account, ASIN, Quality::High)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Account(m) if m.contains("encrypted")));
    }
}
