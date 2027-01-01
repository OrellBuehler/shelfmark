use serde_json::{Value, json};
use shelfmark_app::jobs::JobSnapshot;
use shelfmark_app::openapi::Spec;

use crate::factors::{
    AppCode, AppLogin, AppPasskeyLogin, AppRequest, AuthenticatorSetup, CodeCheck, NewPasskey,
    OwnPasskey, PasskeyLogin, PasskeyRequest, PasswordCheck, RecoveryCodes, SignInMethods,
};
use crate::routes::{
    Account, Change, Credentials, Edit, NewUser, Session, Setup, SignIn, Uploaded,
};

const FILE: &str = "application/octet-stream";

fn bytes() -> Value {
    json!({ "type": "string", "format": "binary" })
}

fn rest(spec: &mut Spec) {
    spec.route("get", "/api/v1/session", "session")
        .gives::<Session>(200);
    spec.route("post", "/api/v1/setup", "setup")
        .takes::<Setup>()
        .nothing(204);
    spec.route("post", "/api/v1/login", "login")
        .takes::<Credentials>()
        .nothing(204);
    spec.route("post", "/api/v1/login/passkey/start", "startPasskeyLogin")
        .gives::<PasskeyRequest>(200);
    spec.route("post", "/api/v1/login/passkey", "passkeyLogin")
        .takes::<PasskeyLogin>()
        .nothing(204);
    spec.route("post", "/api/v1/login/app/start", "startAppLogin")
        .gives::<AppRequest>(200);
    spec.route("post", "/api/v1/login/app/passkey", "passkeyLoginForApp")
        .takes::<AppPasskeyLogin>()
        .gives::<AppCode>(200);
    spec.route("post", "/api/v1/login/app", "appLogin")
        .takes::<AppLogin>()
        .nothing(204);
    spec.route("post", "/api/v1/logout", "logout").nothing(204);
    spec.route("post", "/api/v1/account/password", "changePassword")
        .takes::<Change>()
        .nothing(204);
    spec.route("get", "/api/v1/account/sessions", "sessions")
        .gives::<Vec<SignIn>>(200);
    spec.route("delete", "/api/v1/account/sessions/{id}", "endSession")
        .at::<String>("id")
        .nothing(204);
    spec.route("get", "/api/v1/account/sign-in-methods", "signInMethods")
        .gives::<SignInMethods>(200);
    spec.route("post", "/api/v1/account/two-factor", "startTwoFactor")
        .takes::<PasswordCheck>()
        .gives::<AuthenticatorSetup>(200);
    spec.route(
        "post",
        "/api/v1/account/two-factor/confirm",
        "confirmTwoFactor",
    )
    .takes::<CodeCheck>()
    .gives::<RecoveryCodes>(200);
    spec.route(
        "post",
        "/api/v1/account/two-factor/remove",
        "removeTwoFactor",
    )
    .takes::<PasswordCheck>()
    .nothing(204);
    spec.route(
        "post",
        "/api/v1/account/recovery-codes",
        "renewRecoveryCodes",
    )
    .takes::<PasswordCheck>()
    .gives::<RecoveryCodes>(200);
    spec.route("post", "/api/v1/account/passkeys/start", "startPasskey")
        .takes::<PasswordCheck>()
        .gives::<PasskeyRequest>(200);
    spec.route("post", "/api/v1/account/passkeys", "addPasskey")
        .takes::<NewPasskey>()
        .gives::<OwnPasskey>(201);
    spec.route("delete", "/api/v1/account/passkeys/{id}", "removePasskey")
        .at::<i64>("id")
        .nothing(204);
    spec.route("get", "/api/v1/users", "users")
        .admin()
        .gives::<Vec<Account>>(200);
    spec.route("post", "/api/v1/users", "createUser")
        .admin()
        .takes::<NewUser>()
        .gives::<Account>(201);
    spec.route("patch", "/api/v1/users/{id}", "updateUser")
        .admin()
        .at::<i64>("id")
        .takes::<Edit>()
        .gives::<Account>(200);
    spec.route("delete", "/api/v1/users/{id}", "deleteUser")
        .admin()
        .at::<i64>("id")
        .nothing(204);
    spec.route(
        "delete",
        "/api/v1/users/{id}/sign-in-methods",
        "resetSignInMethods",
    )
    .admin()
    .at::<i64>("id")
    .nothing(204);
    spec.route("post", "/api/v1/uploads", "upload")
        .query::<String>("name", true)
        .body(FILE, bytes())
        .gives::<Uploaded>(200);
    spec.route("put", "/api/v1/uploads/{token}", "uploadMore")
        .at::<String>("token")
        .query::<u64>("offset", true)
        .body(FILE, bytes())
        .gives::<Uploaded>(200);
    spec.route("get", "/api/v1/covers/{id}", "bookCover")
        .at::<i64>("id")
        .query::<u32>("w", false)
        .sends(200, "image/*", bytes());
    spec.route("get", "/api/v1/covers/a/{id}", "audiobookCover")
        .at::<i64>("id")
        .query::<u32>("w", false)
        .sends(200, "image/*", bytes());
    spec.route("get", "/api/v1/books/{id}/{format}", "bookFile")
        .at::<i64>("id")
        .at::<String>("format")
        .header("Range")
        .sends(200, FILE, bytes())
        .sends(206, FILE, bytes());
    spec.route("get", "/api/v1/audiobooks/{id}/files/{n}", "audiobookFile")
        .at::<i64>("id")
        .at::<u32>("n")
        .header("Range")
        .sends(200, FILE, bytes())
        .sends(206, FILE, bytes());
    spec.route("get", "/api/v1/jobs", "jobs")
        .gives::<Vec<JobSnapshot>>(200);
    spec.route("get", "/api/v1/jobs/{id}", "job")
        .at::<u64>("id")
        .gives::<JobSnapshot>(200);
}

pub(crate) fn spec() -> Value {
    let mut spec = Spec::default();
    rest(&mut spec);
    shelfmark_app::describe(&mut spec);
    spec.finish()
}

pub(crate) fn text() -> String {
    format!("{:#}\n", spec())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::LazyLock;

    use jsonschema::{OpenApi, Registry};

    use super::*;

    const FILE: &str = "docs/openapi.json";
    const URI: &str = "https://shelfmark.invalid/openapi.json";
    const JSON: &str = "application/json";

    static SPEC: LazyLock<Value> = LazyLock::new(spec);
    static REGISTRY: LazyLock<Registry<'static>> = LazyLock::new(|| {
        let registry = Registry::new();
        let registry = registry.add(URI, OpenApi::document(&*SPEC)).unwrap();
        registry.prepare().unwrap()
    });

    fn escaped(part: &str) -> String {
        part.replace('~', "~0").replace('/', "~1")
    }

    fn check(pointer: &str, value: &[u8], what: &str) {
        if SPEC.pointer(pointer).is_none() {
            return;
        }
        let value: Value = serde_json::from_slice(value)
            .unwrap_or_else(|_| panic!("{what} is not JSON: {}", String::from_utf8_lossy(value)));
        let validator = jsonschema::options()
            .with_registry(&REGISTRY)
            .build_at(URI, pointer)
            .unwrap();
        let wrong: Vec<String> = validator
            .iter_errors(&value)
            .map(|err| format!("{}: {err}", err.instance_path()))
            .collect();
        assert!(
            wrong.is_empty(),
            "{what} does not match {FILE}: {wrong:?} in {value}"
        );
    }

    pub(crate) fn operation(method: &str, path: &str) -> Option<String> {
        let path = path.split('?').next()?.replacen("/api/v1/", "/api/", 1);
        let path = path.replacen("/api/", "/api/v1/", 1);
        let asked: Vec<&str> = path.split('/').collect();
        let fits = |path: &&String| {
            let known: Vec<&str> = path.split('/').collect();
            known.len() == asked.len()
                && known
                    .iter()
                    .zip(&asked)
                    .all(|(known, asked)| known == asked || known.starts_with('{'))
        };
        let paths = SPEC["paths"].as_object().unwrap();
        let found = paths
            .iter()
            .filter(|(path, methods)| fits(path) && methods.get(method).is_some())
            .min_by_key(|(path, _)| path.matches('{').count())?;
        Some(format!("/paths/{}/{method}", escaped(found.0)))
    }

    pub(crate) fn check_call(operation: &str, sent: &[u8], status: u16, reply: &[u8]) {
        let json = escaped(JSON);
        assert!(
            status >= 400
                || SPEC
                    .pointer(&format!("{operation}/responses/{status}"))
                    .is_some(),
            "{operation} answered {status}, which is not in {FILE}"
        );
        let kind = if status < 400 {
            &status.to_string()
        } else {
            "default"
        };
        let needed = SPEC.pointer(&format!("{operation}/requestBody/required"));
        if status < 400 && (needed == Some(&json!(true)) || !sent.is_empty()) {
            let body = format!("{operation}/requestBody/content/{json}/schema");
            check(&body, sent, &format!("The body of {operation}"));
        }
        let answer = format!("{operation}/responses/{kind}/content/{json}/schema");
        check(&answer, reply, &format!("The answer of {operation}"));
    }

    #[test]
    fn the_written_spec_is_up_to_date() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(FILE);
        let written = std::fs::read_to_string(file).unwrap_or_default();
        assert!(
            written == text(),
            "{FILE} is out of date. Run: cargo run -p shelfmark-server openapi > {FILE}"
        );
    }

    #[test]
    fn every_schema_has_one_clear_name() {
        let schemas = SPEC["components"]["schemas"].as_object().unwrap();
        let unclear: Vec<_> = schemas
            .keys()
            .filter(|name| name.ends_with(|c: char| c.is_ascii_digit()))
            .collect();
        assert!(unclear.is_empty(), "these names are taken: {unclear:?}");
    }
}
