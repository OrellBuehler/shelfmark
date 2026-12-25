use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::sign::Signer;
use crate::{Error, Result};

pub(crate) const ANDROID_DEVICE_TYPE: &str = "A10KISP2GWF0E4";
pub const MAX_ACCOUNTS_FILE: u64 = 1 << 20;

#[derive(Clone, PartialEq)]
pub struct Account {
    pub key: String,
    pub name: String,
    pub email: Option<String>,
    pub locale: String,
    pub domain: Option<&'static str>,
    pub problem: Option<String>,
    pub(crate) adp_token: String,
    pub(crate) private_key: String,
    pub(crate) device_type: String,
    pub(crate) device_serial: String,
    pub(crate) amazon_account_id: String,
    pub(crate) refresh_token: Option<String>,
}

impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Account")
            .field("key", &self.key)
            .field("name", &redacted(&self.name))
            .field("locale", &self.locale)
            .field("domain", &self.domain)
            .field("problem", &self.problem)
            .finish_non_exhaustive()
    }
}

impl Account {
    pub(crate) fn session(&self) -> Result<(&'static str, Signer)> {
        if let Some(problem) = &self.problem {
            return Err(Error::Account(problem.clone()));
        }
        let domain = self
            .domain
            .ok_or_else(|| Error::Account("unknown marketplace".into()))?;
        Ok((domain, Signer::new(&self.private_key, &self.adp_token)?))
    }

    pub(crate) fn device(&self) -> Result<[&str; 3]> {
        let parts = [
            (&self.device_type, "device type"),
            (&self.device_serial, "device serial number"),
            (&self.amazon_account_id, "Amazon account id"),
        ];
        let missing: Vec<&str> = parts
            .iter()
            .filter(|(value, _)| value.is_empty())
            .map(|(_, name)| *name)
            .collect();
        if !missing.is_empty() {
            return Err(Error::Account(format!(
                "the Libation sign-in has no {}, sign in again in Libation to download",
                missing.join(" and ")
            )));
        }
        Ok(parts.map(|(value, _)| value.as_str()))
    }

    pub fn label(&self) -> String {
        match self.domain {
            Some(domain) => format!("{} · audible.{domain}", self.name),
            None => format!("{} · {}", self.name, self.locale),
        }
    }

    pub fn obsolete_registration(&self) -> bool {
        self.device_type != ANDROID_DEVICE_TYPE
            || self.device_serial.len() != 20
            || !self.device_serial.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

pub fn domain_for(locale: &str) -> Option<&'static str> {
    Some(match locale.trim_start_matches("pre-amazon - ") {
        "us" => "com",
        "uk" => "co.uk",
        "germany" => "de",
        "france" => "fr",
        "canada" => "ca",
        "australia" => "com.au",
        "italy" => "it",
        "spain" => "es",
        "india" => "in",
        "japan" => "co.jp",
        "brazil" => "com.br",
        _ => return None,
    })
}

pub fn default_libation_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        candidates.push(home.join("Libation"));
        candidates.push(home.join(".local/share/Libation"));
        candidates.push(home.join("Library/Application Support/Libation"));
    }
    candidates
        .into_iter()
        .map(|d| d.join("AccountsSettings.json"))
        .find(|p| p.is_file())
}

fn secret(tokens: &Value, field: &str) -> std::result::Result<String, String> {
    let node = &tokens[field];
    if node["IsEncrypted"].as_bool() == Some(true) {
        return Err("Libation stores this sign-in encrypted".into());
    }
    match node["Value"].as_str() {
        Some(v) if !v.is_empty() => Ok(v.to_string()),
        _ => Err("the sign-in is incomplete, sign in again in Libation".into()),
    }
}

fn redacted(name: &str) -> String {
    if name.contains('@') {
        mask(name)
    } else {
        name.to_string()
    }
}

fn mask(id: &str) -> String {
    let short = |s: &str| {
        let head: String = s.chars().take(2).collect();
        format!("{head}…")
    };
    match id.split_once('@') {
        Some((user, host)) => format!("{}@{}", short(user), host),
        None => short(id),
    }
}

fn stable_key(id: &str, locale: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in id.bytes().chain(locale.bytes()) {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub fn parse_libation(text: &str) -> Result<Vec<Account>> {
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
    let accounts = root["Accounts"]
        .as_array()
        .ok_or_else(|| Error::Account("the file has no accounts".into()))?;
    Ok(accounts
        .iter()
        .map(|a| {
            let tokens = &a["IdentityTokens"];
            let id = a["AccountId"].as_str().unwrap_or_default();
            let locale = tokens["LocaleName"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let domain = domain_for(&locale);
            let adp = secret(tokens, "AdpToken");
            let key = secret(tokens, "PrivateKey");
            let problem = if domain.is_none() {
                Some(format!("unknown marketplace: {locale}"))
            } else {
                adp.as_ref().err().or(key.as_ref().err()).cloned()
            };
            let nickname = a["AccountName"].as_str().unwrap_or_default();
            let plain = |field: &str| tokens[field].as_str().unwrap_or_default().to_string();
            Account {
                key: stable_key(id, &locale),
                name: if nickname.is_empty() || nickname.contains('@') {
                    id.to_string()
                } else {
                    nickname.to_string()
                },
                email: [id, a["Email"].as_str().unwrap_or_default()]
                    .into_iter()
                    .find(|text| text.contains('@'))
                    .map(str::to_string),
                locale,
                domain,
                problem,
                adp_token: adp.unwrap_or_default(),
                private_key: key.unwrap_or_default(),
                device_type: plain("DeviceType"),
                device_serial: plain("DeviceSerialNumber"),
                amazon_account_id: plain("AmazonAccountId"),
                refresh_token: secret(tokens, "RefreshToken").ok(),
            }
        })
        .collect())
}

pub fn remove_account(existing: &str, key: &str) -> Result<Option<String>> {
    let mut root: Value = serde_json::from_str(existing.trim_start_matches('\u{feff}'))?;
    let list = root["Accounts"]
        .as_array_mut()
        .ok_or_else(|| Error::Account("the file has no accounts".into()))?;
    let found = list.iter().position(|a| {
        let id = a["AccountId"].as_str().unwrap_or_default();
        let locale = a["IdentityTokens"]["LocaleName"]
            .as_str()
            .unwrap_or_default();
        stable_key(id, locale) == key
    });
    let Some(at) = found else {
        return Ok(None);
    };
    list.remove(at);
    Ok(Some(serde_json::to_string_pretty(&root)?))
}

pub fn set_email(existing: &str, key: &str, email: &str) -> Result<Option<String>> {
    let mut root: Value = serde_json::from_str(existing.trim_start_matches('\u{feff}'))?;
    let found = root["Accounts"].as_array_mut().and_then(|list| {
        list.iter_mut().find(|a| {
            let id = a["AccountId"].as_str().unwrap_or_default();
            let locale = a["IdentityTokens"]["LocaleName"]
                .as_str()
                .unwrap_or_default();
            stable_key(id, locale) == key
        })
    });
    let Some(account) = found else {
        return Ok(None);
    };
    account["Email"] = email.into();
    Ok(Some(serde_json::to_string_pretty(&root)?))
}

pub fn read_libation(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_ACCOUNTS_FILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ACCOUNTS_FILE {
        return Err(Error::Account(format!(
            "the Libation accounts file is larger than {} MiB",
            MAX_ACCOUNTS_FILE >> 20
        )));
    }
    String::from_utf8(bytes)
        .map_err(|_| Error::Account("the Libation accounts file is not valid text".into()))
}

pub fn load_libation(path: &Path) -> Result<Vec<Account>> {
    parse_libation(&read_libation(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_accounts_and_flags_unusable_ones() {
        let json = r#"{"Accounts":[
          {"AccountId":"someone@example.com","AccountName":"someone@example.com - us",
           "IdentityTokens":{"LocaleName":"us","AdpToken":{"Value":"{enc:x}"},"PrivateKey":{"Value":"PEM"},
             "DeviceType":"A10KISP2GWF0E4","DeviceSerialNumber":"0123456789ABCDEF0123","AmazonAccountId":"A1TESTCUSTOMER0001"}},
          {"AccountId":"other@example.com","AccountName":"Family",
           "IdentityTokens":{"LocaleName":"germany","AdpToken":{"Value":"x","IsEncrypted":true},"PrivateKey":{"Value":"PEM"}}},
          {"AccountId":"x","AccountName":"","IdentityTokens":{"LocaleName":"mars","AdpToken":{"Value":"a"},"PrivateKey":{"Value":"b"}}},
          {"AccountId":"y","AccountName":"Empty","IdentityTokens":{"LocaleName":"uk","AdpToken":{"Value":""},"PrivateKey":{"Value":"b"}}}
        ]}"#;
        let a = parse_libation(json).unwrap();
        assert_eq!(a.len(), 4);
        assert_eq!(
            (a[0].name.as_str(), a[0].domain, a[0].problem.as_ref()),
            ("someone@example.com", Some("com"), None)
        );
        assert_eq!(
            a[0].device().unwrap(),
            [
                "A10KISP2GWF0E4",
                "0123456789ABCDEF0123",
                "A1TESTCUSTOMER0001"
            ]
        );
        assert!(a[1].device().is_err());
        assert_eq!(a[1].name, "Family");
        assert!(a[1].problem.as_ref().unwrap().contains("encrypted"));
        assert!(a[2].problem.as_ref().unwrap().contains("marketplace"));
        assert!(a[3].problem.as_ref().unwrap().contains("sign in again"));
        assert_ne!(a[0].key, a[1].key);
        assert_eq!(a[0].key, parse_libation(json).unwrap()[0].key);
        assert!(parse_libation("{}").is_err());
    }

    #[test]
    fn device_details_are_only_needed_for_downloads() {
        let json = r#"{"Accounts":[
          {"AccountId":"a","AccountName":"Full","IdentityTokens":{"LocaleName":"us","AdpToken":{"Value":"tok"},"PrivateKey":{"Value":"PEM"},
             "DeviceType":"A10KISP2GWF0E4","DeviceSerialNumber":"0123456789abcdef0123","AmazonAccountId":"A1TESTCUSTOMER0001"}},
          {"AccountId":"b","AccountName":"Bare","IdentityTokens":{"LocaleName":"us","AdpToken":{"Value":"tok"},"PrivateKey":{"Value":"PEM"}}},
          {"AccountId":"c","AccountName":"Old","IdentityTokens":{"LocaleName":"us","AdpToken":{"Value":"tok"},"PrivateKey":{"Value":"PEM"},
             "DeviceType":"A2CZJZGLK2JJVM","DeviceSerialNumber":"0123456789ABCDEF0123456789ABCDEF01234567","AmazonAccountId":"A1"}}
        ]}"#;
        let a = parse_libation(json).unwrap();
        assert!(a.iter().all(|x| x.problem.is_none()));
        assert_eq!(
            a[0].device().unwrap(),
            [
                "A10KISP2GWF0E4",
                "0123456789abcdef0123",
                "A1TESTCUSTOMER0001"
            ]
        );
        assert!(!a[0].obsolete_registration());
        let message = a[1].device().unwrap_err().to_string();
        assert!(
            message.contains("device type")
                && message.contains("serial number")
                && message.contains("account id")
        );
        assert!(a[1].obsolete_registration());
        assert!(a[2].device().is_ok());
        assert!(a[2].obsolete_registration());
    }

    #[test]
    fn debug_output_hides_secrets() {
        let json = r#"{"Accounts":[{"AccountId":"a","AccountName":"Full","IdentityTokens":{"LocaleName":"us",
          "AdpToken":{"Value":"SECRET-TOKEN"},"PrivateKey":{"Value":"SECRET-KEY"},
          "DeviceType":"A10KISP2GWF0E4","DeviceSerialNumber":"SERIAL123","AmazonAccountId":"CUSTOMER123"}}]}"#;
        let shown = format!("{:?}", parse_libation(json).unwrap()[0]);
        for secret in ["SECRET-TOKEN", "SECRET-KEY", "SERIAL123", "CUSTOMER123"] {
            assert!(!shown.contains(secret), "{shown}");
        }
        assert!(shown.contains("Full"));
    }

    #[test]
    fn an_account_without_a_nickname_shows_its_full_id_but_not_in_debug_output() {
        let json = r#"{"Accounts":[{"AccountId":"someone@example.com","AccountName":"someone@example.com - de",
          "IdentityTokens":{"LocaleName":"germany","AdpToken":{"Value":"t"},"PrivateKey":{"Value":"k"}}}]}"#;
        let a = &parse_libation(json).unwrap()[0];
        assert_eq!(a.name, "someone@example.com");
        assert_eq!(a.label(), "someone@example.com · audible.de");
        assert!(!format!("{a:?}").contains("someone@"));
    }

    #[test]
    fn one_account_is_removed_by_its_key() {
        let json = r#"{"Other":1,"Accounts":[
          {"AccountId":"a","AccountName":"A","IdentityTokens":{"LocaleName":"us"}},
          {"AccountId":"b","AccountName":"B","IdentityTokens":{"LocaleName":"germany"}}]}"#;
        let accounts = parse_libation(json).unwrap();
        let left = remove_account(json, &accounts[0].key).unwrap().unwrap();
        let kept = parse_libation(&left).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].key, accounts[1].key);
        assert!(left.contains("\"Other\""));
        assert_eq!(remove_account(json, "missing").unwrap(), None);
        assert!(remove_account("{}", "k").is_err());
    }

    #[test]
    fn marketplaces() {
        assert_eq!(domain_for("germany"), Some("de"));
        assert_eq!(domain_for("pre-amazon - uk"), Some("co.uk"));
        assert_eq!(domain_for("nowhere"), None);
    }

    #[test]
    fn a_file_over_a_mebibyte_is_refused_before_it_is_parsed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("AccountsSettings.json");
        let head = br#"{"Accounts":[],"Pad":""#;
        let tail = br#""}"#;
        let fill = |size: u64| {
            let mut bytes = head.to_vec();
            bytes.resize(size as usize - tail.len(), b' ');
            bytes.extend_from_slice(tail);
            std::fs::write(&file, bytes).unwrap();
        };
        fill(MAX_ACCOUNTS_FILE);
        assert!(load_libation(&file).unwrap().is_empty());
        assert!(read_libation(&file).is_ok());
        fill(MAX_ACCOUNTS_FILE + 1);
        for result in [
            read_libation(&file).map(|_| ()),
            load_libation(&file).map(|_| ()),
        ] {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("larger than 1 MiB")
            );
        }
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        assert!(
            load_libation(&file)
                .unwrap_err()
                .to_string()
                .contains("not valid text")
        );
    }
}
