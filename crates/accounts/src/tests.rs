use std::sync::Arc;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

const PASSWORD: &str = "correct horse battery";
const T0: i64 = 1_800_000_000_000;
const MINUTE: i64 = 60 * 1000;
const BACK_TO_9: &str = "DROP TABLE totp; DROP TABLE recovery_code; DROP TABLE passkey;
     ALTER TABLE users DROP COLUMN handle;";
const BACK_TO_7: &str = "DROP TABLE device_log; DROP TABLE device_crash;
     ALTER TABLE device_sync DROP COLUMN detail;
     DROP TABLE device_look; DROP TABLE device_screen; DROP TABLE device_catalogue;";

fn open() -> (TempDir, Accounts) {
    let dir = tempfile::tempdir().unwrap();
    let accounts = Accounts::open(dir.path()).unwrap();
    (dir, accounts)
}

fn add(accounts: &Accounts, name: &str, role: Role) -> User {
    accounts.create(name, Some(PASSWORD), role).unwrap()
}

impl Accounts {
    fn login(
        &self,
        name: &str,
        password: &str,
        agent: &str,
        now: i64,
    ) -> Result<Option<(String, User)>> {
        match self.enter(name, password, None, now)? {
            Entry::Open(user) => Ok(Some((self.begin(user.id, agent, now)?, user))),
            _ => Ok(None),
        }
    }
}

fn sign_in(accounts: &Accounts, user: &User) -> String {
    accounts.begin(user.id, "test", T0).unwrap()
}

fn rows(accounts: &Accounts, sql: &str) -> i64 {
    accounts.conn().query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn ids_start_at_one_and_are_never_reused() {
    let (_dir, accounts) = open();
    let first = add(&accounts, "ann", Role::Admin);
    let second = add(&accounts, "bob", Role::Member);
    let third = add(&accounts, "cy", Role::Member);
    assert_eq!((first.id, second.id, third.id), (1, 2, 3));
    accounts.delete(third.id).unwrap();
    assert_eq!(add(&accounts, "di", Role::Member).id, 4);
    assert!(accounts.user(0).unwrap().is_none());
    let zero = accounts.conn().execute(
        "INSERT INTO users (id, name, role, created) VALUES (0, 'zero', 'member', 0)",
        [],
    );
    assert!(zero.is_err(), "0 is the desktop user");
}

#[test]
fn names_are_trimmed_limited_and_unique_without_regard_to_case() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "  Ann  ", Role::Admin);
    assert_eq!(ann.name, "Ann");
    for name in ["ann", "ANN", " aNn "] {
        let taken = accounts.create(name, Some(PASSWORD), Role::Member);
        assert!(matches!(taken, Err(Error::Conflict(_))), "{name}");
    }
    let long = "x".repeat(MAX_NAME);
    assert_eq!(add(&accounts, &long, Role::Member).name, long);
    for name in [
        "",
        "   ",
        &"x".repeat(MAX_NAME + 1),
        "tab\there",
        "new\nline",
    ] {
        let refused = accounts.create(name, Some(PASSWORD), Role::Member);
        assert!(matches!(refused, Err(Error::Invalid(_))), "{name:?}");
    }
    let wide = "é".repeat(MAX_NAME);
    assert_eq!(add(&accounts, &wide, Role::Member).name, wide);
    assert_eq!(accounts.count().unwrap(), 3);
}

#[test]
fn names_with_hidden_or_direction_changing_characters_are_refused() {
    let (_dir, accounts) = open();
    for name in [
        "a\u{200b}b",
        "a\u{200c}b",
        "a\u{200d}b",
        "a\u{200e}b",
        "a\u{200f}b",
        "a\u{202a}b",
        "a\u{202e}b",
        "a\u{2028}b",
        "a\u{2029}b",
        "a\u{2060}b",
        "a\u{2065}b",
        "a\u{2066}b",
        "a\u{2069}b",
        "a\u{206f}b",
        "a\u{feff}b",
        "\u{feff}ann",
        "a\u{00ad}b",
        "a\u{0085}b",
        "a\u{007f}b",
        "a\u{0000}b",
        "a\u{e0041}b",
    ] {
        assert!(matches!(clean(name), Err(Error::Invalid(_))), "{name:?}");
        let refused = accounts.create(name, Some(PASSWORD), Role::Member);
        assert!(matches!(refused, Err(Error::Invalid(_))), "{name:?}");
        assert!(
            accounts.proxy_user(name, None).unwrap().is_none(),
            "{name:?}"
        );
    }
    for name in [
        "Zoë",
        "李雷",
        "o'brien",
        "ann-2",
        "a b",
        "Ünal",
        "ann\u{fe0f}",
    ] {
        assert_eq!(clean(name).unwrap(), name);
    }
    assert_eq!(accounts.count().unwrap(), 0);
}

#[test]
fn passwords_are_stored_as_argon2id_and_checked_by_length() {
    let (_dir, accounts) = open();
    for short in ["", "eleven char"] {
        let refused = accounts.create("ann", Some(short), Role::Admin);
        assert!(matches!(refused, Err(Error::Invalid(_))), "{short:?}");
    }
    let long = "x".repeat(MAX_PASSWORD + 1);
    assert!(matches!(
        accounts.create("ann", Some(&long), Role::Admin),
        Err(Error::Invalid(_))
    ));
    assert_eq!(accounts.count().unwrap(), 0);
    assert!(
        accounts
            .create("ann", Some("zwölf zeichen"), Role::Admin)
            .is_ok()
    );

    let stored: String = accounts
        .conn()
        .query_row("SELECT password_hash FROM users", [], |r| r.get(0))
        .unwrap();
    assert!(stored.starts_with("$argon2id$v=19$"), "{stored}");
    assert!(!stored.contains("zwölf"));
    assert!(accounts.dummy.starts_with("$argon2id$v=19$"));
    assert!(matches("zwölf zeichen", &stored));
    assert!(!matches("zwölf zeichem", &stored));
    let again = add(&accounts, "bob", Role::Member);
    let other: String = accounts
        .conn()
        .query_row(
            "SELECT password_hash FROM users WHERE id = ?1",
            [again.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_ne!(
        other.split('$').nth(4),
        stored.split('$').nth(4),
        "every hash has its own salt"
    );
}

#[test]
fn logging_in_needs_a_known_enabled_user_with_the_right_password() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "Ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let none = accounts.create("proxy", None, Role::Member).unwrap();
    assert!(!none.has_password);

    let (token, user) = accounts
        .login(" ann ", PASSWORD, "Firefox", T0)
        .unwrap()
        .unwrap();
    assert_eq!(user, ann);
    assert_eq!(token.len(), 64);
    assert!(accounts.resolve(&token, T0).unwrap().is_some());

    assert!(
        accounts
            .login("ann", "wrong password!", "", T0)
            .unwrap()
            .is_none()
    );
    assert!(
        accounts
            .login("nobody", PASSWORD, "", T0)
            .unwrap()
            .is_none()
    );
    assert!(accounts.login("proxy", PASSWORD, "", T0).unwrap().is_none());
    assert!(accounts.login("proxy", "", "", T0).unwrap().is_none());
    assert!(accounts.login("", "", "", T0).unwrap().is_none());

    accounts
        .update(
            bob.id,
            Patch {
                disabled: Some(true),
                ..Patch::default()
            },
        )
        .unwrap();
    assert!(accounts.login("bob", PASSWORD, "", T0).unwrap().is_none());
    accounts
        .update(
            bob.id,
            Patch {
                disabled: Some(false),
                ..Patch::default()
            },
        )
        .unwrap();
    assert!(accounts.login("bob", PASSWORD, "", T0).unwrap().is_some());
}

#[test]
fn the_database_keeps_only_the_hash_of_a_session_token() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let token = sign_in(&accounts, &ann);
    assert_eq!(token.len(), 64);
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(token, sign_in(&accounts, &ann));

    let stored: Vec<Vec<u8>> = {
        let conn = accounts.conn();
        let mut stmt = conn.prepare("SELECT token_hash FROM sessions").unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(stored.len(), 2);
    assert!(stored.contains(&digest(&SHA256, token.as_bytes()).as_ref().to_vec()));
    assert!(stored.iter().all(|hash| hash.len() == 32));
    assert!(stored.iter().all(|hash| hash != token.as_bytes()));
}

#[test]
fn a_session_slides_for_thirty_days_and_is_written_once_a_minute() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let token = accounts.begin(ann.id, "agent", T0).unwrap();
    let times = |accounts: &Accounts| -> (i64, i64) {
        accounts
            .conn()
            .query_row("SELECT last_seen, expires FROM sessions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap()
    };
    assert_eq!(times(&accounts), (T0, T0 + LIFETIME));
    assert_eq!(LIFETIME, 30 * 24 * 60 * 60 * 1000);

    let signed = accounts.resolve(&token, T0 + MINUTE - 1).unwrap().unwrap();
    assert_eq!(signed.user, ann);
    assert!(!signed.touched);
    assert_eq!(
        times(&accounts),
        (T0, T0 + LIFETIME),
        "no write within a minute"
    );
    assert!(
        accounts
            .resolve(&token, T0 + MINUTE)
            .unwrap()
            .unwrap()
            .touched
    );
    assert_eq!(times(&accounts), (T0 + MINUTE, T0 + MINUTE + LIFETIME));
    let quiet = accounts
        .resolve(&token, T0 + MINUTE + 5000)
        .unwrap()
        .unwrap();
    assert!(!quiet.touched);
    assert_eq!(times(&accounts).0, T0 + MINUTE);

    let later = T0 + 20 * 24 * 60 * MINUTE;
    accounts.resolve(&token, later).unwrap().unwrap();
    let last = times(&accounts).1;
    assert_eq!(last, later + LIFETIME);
    assert!(accounts.resolve(&token, last).unwrap().is_none());

    let edge = accounts.begin(ann.id, "", T0).unwrap();
    assert!(
        accounts
            .resolve(&edge, T0 + LIFETIME - 1)
            .unwrap()
            .is_some()
    );
    let gone = accounts.begin(ann.id, "", T0).unwrap();
    assert!(
        accounts.resolve(&gone, T0 + LIFETIME).unwrap().is_none(),
        "it ends at the expiry"
    );
}

#[test]
fn unknown_malformed_and_expired_tokens_resolve_to_nothing() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let token = sign_in(&accounts, &ann);
    let upper = token.to_uppercase();
    for bad in [
        "",
        "x",
        &token[..63],
        &format!("{token}0"),
        &upper,
        &"0".repeat(64),
        &"g".repeat(64),
        "ß".repeat(32).as_str(),
    ] {
        assert!(accounts.resolve(bad, T0).unwrap().is_none(), "{bad:?}");
    }
    assert!(accounts.resolve(&token, T0 + LIFETIME).unwrap().is_none());
    assert_eq!(accounts.purge(T0 + LIFETIME - 1).unwrap(), 0);
    assert_eq!(accounts.purge(T0 + LIFETIME).unwrap(), 1);
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM sessions"), 0);
}

#[test]
fn purging_removes_only_expired_sessions() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let old = accounts.begin(ann.id, "", T0).unwrap();
    let fresh = accounts
        .begin(ann.id, "", T0 + 10 * 24 * 60 * MINUTE)
        .unwrap();
    let now = T0 + 31 * 24 * 60 * MINUTE;
    assert_eq!(accounts.purge(now).unwrap(), 1);
    assert!(accounts.resolve(&old, now).unwrap().is_none());
    assert!(accounts.resolve(&fresh, now).unwrap().is_some());
}

#[test]
fn ending_a_session_leaves_the_others() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let (one, two) = (sign_in(&accounts, &ann), sign_in(&accounts, &ann));
    accounts.end(&one).unwrap();
    accounts.end(&one).unwrap();
    accounts.end("not a token").unwrap();
    assert!(accounts.resolve(&one, T0).unwrap().is_none());
    assert!(accounts.resolve(&two, T0).unwrap().is_some());
}

#[test]
fn sessions_are_listed_by_opaque_id_and_revoked_only_by_their_owner() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let first = accounts.begin(ann.id, "Firefox\nOS", T0).unwrap();
    let second = accounts.begin(ann.id, &"a".repeat(500), T0 + 1000).unwrap();
    let theirs = sign_in(&accounts, &bob);
    let current = accounts
        .resolve(&second, T0 + 1000)
        .unwrap()
        .unwrap()
        .session;
    assert_eq!(current.len(), 16);
    assert!(!second.contains(&current));

    let listed = accounts.sessions(ann.id, &current, T0 + 2000).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, current);
    assert!(listed[0].current);
    assert_eq!(listed[0].agent.len(), MAX_AGENT);
    assert_eq!(
        (listed[0].created, listed[0].last_seen),
        (T0 + 1000, T0 + 1000)
    );
    assert!(!listed[1].current);
    assert_eq!(listed[1].agent, "FirefoxOS");
    assert!(
        accounts
            .sessions(ann.id, &current, T0 + LIFETIME + 5000)
            .unwrap()
            .is_empty(),
        "expired sessions are not listed"
    );

    let other = accounts.resolve(&first, T0).unwrap().unwrap().session;
    assert!(!accounts.revoke(bob.id, &other).unwrap());
    assert!(!accounts.revoke(ann.id, "nope").unwrap());
    assert!(!accounts.revoke(ann.id, &"0".repeat(16)).unwrap());
    if other != other.to_uppercase() {
        assert!(!accounts.revoke(ann.id, &other.to_uppercase()).unwrap());
    }
    assert!(accounts.resolve(&first, T0).unwrap().is_some());
    assert!(accounts.revoke(ann.id, &other).unwrap());
    assert!(!accounts.revoke(ann.id, &other).unwrap());
    assert!(accounts.resolve(&first, T0).unwrap().is_none());
    assert!(accounts.resolve(&second, T0).unwrap().is_some());
    assert!(accounts.resolve(&theirs, T0).unwrap().is_some());
}

#[test]
fn changing_a_password_needs_the_current_one_and_ends_the_other_sessions() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let (keep, other) = (sign_in(&accounts, &ann), sign_in(&accounts, &ann));
    let bobs = sign_in(&accounts, &bob);
    let current = accounts.resolve(&keep, T0).unwrap().unwrap().session;

    assert!(
        !accounts
            .change_password(ann.id, "not the password", "another password", &current)
            .unwrap()
    );
    assert!(accounts.resolve(&other, T0).unwrap().is_some());
    assert!(matches!(
        accounts.change_password(ann.id, PASSWORD, "short", &current),
        Err(Error::Invalid(_))
    ));
    assert!(accounts.login("ann", PASSWORD, "", T0).unwrap().is_some());

    assert!(
        accounts
            .change_password(ann.id, PASSWORD, "another password", &current)
            .unwrap()
    );
    assert!(accounts.resolve(&keep, T0).unwrap().is_some());
    assert!(accounts.resolve(&other, T0).unwrap().is_none());
    assert!(accounts.resolve(&bobs, T0).unwrap().is_some());
    assert!(accounts.login("ann", PASSWORD, "", T0).unwrap().is_none());
    assert!(
        accounts
            .login("ann", "another password", "", T0)
            .unwrap()
            .is_some()
    );

    let none = accounts.create("proxy", None, Role::Member).unwrap();
    assert!(matches!(
        accounts.change_password(none.id, "", "another password", ""),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        accounts.change_password(99, PASSWORD, "another password", ""),
        Err(Error::Missing)
    ));
    assert!(
        accounts
            .change_password(bob.id, PASSWORD, "bobs new password", "")
            .unwrap()
    );
    assert!(accounts.resolve(&bobs, T0).unwrap().is_none());
}

#[test]
fn an_admin_changing_a_password_or_disabling_a_user_ends_their_sessions() {
    let (_dir, accounts) = open();
    add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let cy = add(&accounts, "cy", Role::Member);
    let (one, two) = (sign_in(&accounts, &bob), sign_in(&accounts, &bob));
    let cys = sign_in(&accounts, &cy);

    let updated = accounts
        .update(
            bob.id,
            Patch {
                password: Some("brand new password".into()),
                ..Patch::default()
            },
        )
        .unwrap();
    assert!(updated.has_password);
    assert!(accounts.resolve(&one, T0).unwrap().is_none());
    assert!(accounts.resolve(&two, T0).unwrap().is_none());
    assert!(accounts.login("bob", PASSWORD, "", T0).unwrap().is_none());
    let (token, _) = accounts
        .login("bob", "brand new password", "", T0)
        .unwrap()
        .unwrap();

    accounts
        .update(
            bob.id,
            Patch {
                role: Some(Role::Admin),
                ..Patch::default()
            },
        )
        .unwrap();
    assert!(
        accounts.resolve(&token, T0).unwrap().is_some(),
        "a role change keeps the sessions"
    );
    let disabled = accounts
        .update(
            bob.id,
            Patch {
                disabled: Some(true),
                ..Patch::default()
            },
        )
        .unwrap();
    assert!(disabled.disabled);
    assert_eq!(disabled.role, Role::Admin);
    assert!(accounts.resolve(&token, T0).unwrap().is_none());
    assert_eq!(
        rows(&accounts, "SELECT COUNT(*) FROM sessions WHERE user_id = 2"),
        0
    );
    assert!(accounts.resolve(&cys, T0).unwrap().is_some());

    let signed_in = accounts.begin(bob.id, "", T0).unwrap();
    assert!(
        accounts.resolve(&signed_in, T0).unwrap().is_none(),
        "a disabled user's session never resolves"
    );
    assert!(matches!(
        accounts.update(
            bob.id,
            Patch {
                password: Some("short".into()),
                ..Patch::default()
            }
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        accounts.update(99, Patch::default()),
        Err(Error::Missing)
    ));
}

#[test]
fn no_operation_leaves_zero_enabled_admins() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let token = sign_in(&accounts, &ann);
    let conflict = |result: Result<User>| matches!(result, Err(Error::Conflict(_)));
    let patch = |role, disabled| Patch {
        role,
        disabled,
        password: None,
    };

    assert!(conflict(
        accounts.update(ann.id, patch(Some(Role::Member), None))
    ));
    assert!(conflict(accounts.update(ann.id, patch(None, Some(true)))));
    assert!(conflict(accounts.update(
        ann.id,
        Patch {
            role: Some(Role::Member),
            password: Some("a new password!".into()),
            disabled: None
        }
    )));
    assert!(matches!(accounts.delete(ann.id), Err(Error::Conflict(_))));
    assert_eq!(
        accounts.user(ann.id).unwrap().unwrap(),
        ann,
        "nothing changed"
    );
    assert!(accounts.resolve(&token, T0).unwrap().is_some());
    assert!(accounts.login("ann", PASSWORD, "", T0).unwrap().is_some());
    assert!(
        accounts
            .update(ann.id, patch(Some(Role::Admin), Some(false)))
            .is_ok()
    );

    accounts
        .update(bob.id, patch(Some(Role::Admin), None))
        .unwrap();
    accounts
        .update(ann.id, patch(Some(Role::Member), None))
        .unwrap();
    assert!(conflict(accounts.update(bob.id, patch(None, Some(true)))));
    assert!(matches!(accounts.delete(bob.id), Err(Error::Conflict(_))));
    accounts
        .update(ann.id, patch(Some(Role::Admin), None))
        .unwrap();
    accounts.update(bob.id, patch(None, Some(true))).unwrap();
    assert!(
        conflict(accounts.update(ann.id, patch(Some(Role::Member), None))),
        "a disabled admin does not count"
    );
    assert!(matches!(accounts.delete(ann.id), Err(Error::Conflict(_))));
    accounts.delete(bob.id).unwrap();
    assert_eq!(accounts.count().unwrap(), 1);
    assert!(matches!(accounts.delete(bob.id), Err(Error::Missing)));
}

#[test]
fn deleting_a_user_removes_their_sessions_and_preferences() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let token = sign_in(&accounts, &bob);
    accounts.set(bob.id, "reader", json!({"size": 3})).unwrap();
    accounts.set(ann.id, "reader", json!({"size": 1})).unwrap();
    accounts.delete(bob.id).unwrap();
    assert!(accounts.resolve(&token, T0).unwrap().is_none());
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM sessions"), 0);
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM prefs"), 1);
    assert_eq!(accounts.get(bob.id).unwrap(), json!({}));
    assert!(accounts.set(bob.id, "reader", json!(1)).is_err());
    assert_eq!(
        accounts.get(ann.id).unwrap(),
        json!({"reader": {"size": 1}})
    );
}

#[test]
fn setup_creates_the_first_admin_exactly_once() {
    let (_dir, accounts) = open();
    assert!(matches!(
        accounts.setup("ann", "short"),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        accounts.setup(" ", PASSWORD),
        Err(Error::Invalid(_))
    ));
    assert_eq!(accounts.count().unwrap(), 0);
    let ann = accounts.setup("ann", PASSWORD).unwrap();
    assert_eq!((ann.id, ann.role), (1, Role::Admin));
    assert!(ann.has_password && !ann.disabled);
    assert!(matches!(
        accounts.setup("bob", PASSWORD),
        Err(Error::Conflict(_))
    ));
    assert_eq!(accounts.count().unwrap(), 1);

    let (_dir, accounts) = open();
    let accounts = Arc::new(accounts);
    let racers: Vec<_> = (0..4)
        .map(|i| {
            let accounts = accounts.clone();
            std::thread::spawn(move || accounts.setup(&format!("user{i}"), PASSWORD).is_ok())
        })
        .collect();
    let wins: usize = racers
        .into_iter()
        .map(|racer| usize::from(racer.join().unwrap()))
        .sum();
    assert_eq!(wins, 1);
    assert_eq!(accounts.count().unwrap(), 1);
}

#[test]
fn without_an_admin_name_the_first_proxy_user_is_the_admin() {
    let (_dir, accounts) = open();
    let first = accounts.proxy_user("alice", None).unwrap().unwrap();
    assert_eq!(
        (first.id, first.role, first.has_password),
        (1, Role::Admin, false)
    );
    let again = accounts.proxy_user(" ALICE ", None).unwrap().unwrap();
    assert_eq!(again, first);
    let bob = accounts.proxy_user("bob", None).unwrap().unwrap();
    assert_eq!((bob.id, bob.role), (2, Role::Member));
    let admin = accounts.proxy_user("admin", None).unwrap().unwrap();
    assert_eq!(admin.role, Role::Member);

    assert!(accounts.proxy_user("", None).unwrap().is_none());
    assert!(accounts.proxy_user("a\nb", None).unwrap().is_none());
    assert!(
        accounts
            .proxy_user(&"x".repeat(65), None)
            .unwrap()
            .is_none()
    );
    assert_eq!(accounts.count().unwrap(), 3);

    accounts
        .update(
            bob.id,
            Patch {
                disabled: Some(true),
                ..Patch::default()
            },
        )
        .unwrap();
    assert!(accounts.proxy_user("bob", None).unwrap().is_none());
    assert_eq!(accounts.count().unwrap(), 3);
}

#[test]
fn with_an_admin_name_only_that_name_becomes_an_admin() {
    let (_dir, accounts) = open();
    let alice = accounts.proxy_user("alice", Some("root")).unwrap().unwrap();
    assert_eq!((alice.id, alice.role), (1, Role::Member));
    assert!(accounts.adopter().unwrap().is_none());
    let bob = accounts.proxy_user("bob", Some("root")).unwrap().unwrap();
    assert_eq!(bob.role, Role::Member);
    let root = accounts.proxy_user("Root", Some("root")).unwrap().unwrap();
    assert_eq!((root.id, root.role), (3, Role::Admin));
    assert_eq!(accounts.adopter().unwrap().unwrap().id, root.id);
    let again = accounts.proxy_user("ROOT", Some("root")).unwrap().unwrap();
    assert_eq!(again, root);
}

#[test]
fn the_admin_name_does_not_promote_a_user_that_already_exists() {
    let (_dir, accounts) = open();
    add(&accounts, "ann", Role::Admin);
    add(&accounts, "root", Role::Member);
    let root = accounts.proxy_user("root", Some("root")).unwrap().unwrap();
    assert_eq!(root.role, Role::Member);
}

#[test]
fn preferences_round_trip_per_user_and_obey_their_limits() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    assert_eq!(accounts.get(ann.id).unwrap(), json!({}));

    accounts
        .set(ann.id, "library", json!({"view": "grid", "sizes": [1, 2]}))
        .unwrap();
    accounts.set(ann.id, "reader", json!("serif")).unwrap();
    accounts.set(bob.id, "library", json!(null)).unwrap();
    assert_eq!(
        accounts.get(ann.id).unwrap(),
        json!({"library": {"view": "grid", "sizes": [1, 2]}, "reader": "serif"})
    );
    assert_eq!(accounts.get(bob.id).unwrap(), json!({"library": null}));
    accounts.set(ann.id, "reader", json!({"font": 2})).unwrap();
    assert_eq!(accounts.get(ann.id).unwrap()["reader"], json!({"font": 2}));
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM prefs"), 3);

    for refused in [
        "",
        "k",
        "Reader",
        "reader ",
        "library:2",
        "__proto__",
        "big",
    ] {
        let err = accounts.set(ann.id, refused, json!(1)).unwrap_err();
        assert!(err.contains("library, reader"), "{refused:?}: {err}");
    }
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM prefs"), 3);

    let fits = Value::String("v".repeat(MAX_VALUE - 2));
    accounts.set(ann.id, "library", fits.clone()).unwrap();
    assert_eq!(accounts.get(ann.id).unwrap()["library"], fits);
    let large = Value::String("v".repeat(MAX_VALUE - 1));
    let refused = accounts.set(ann.id, "library", large).unwrap_err();
    assert!(refused.contains("64 KiB"), "{refused}");
    assert_eq!(
        accounts.get(ann.id).unwrap()["library"],
        fits,
        "a refused write changes nothing"
    );
    assert!(
        accounts
            .set(ann.id, "library", json!(["é".repeat(MAX_VALUE / 2)]))
            .is_err()
    );
}

#[test]
fn the_database_survives_a_reopen_and_refuses_a_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let token = {
        let accounts = Accounts::open(dir.path()).unwrap();
        let ann = add(&accounts, "ann", Role::Admin);
        accounts.set(ann.id, "reader", json!(1)).unwrap();
        sign_in(&accounts, &ann)
    };
    let accounts = Accounts::open(dir.path()).unwrap();
    assert_eq!(accounts.count().unwrap(), 1);
    assert!(accounts.resolve(&token, T0).unwrap().is_some());
    assert_eq!(accounts.get(1).unwrap(), json!({"reader": 1}));
    assert!(accounts.login("ann", PASSWORD, "", T0).unwrap().is_some());
    assert_eq!(rows(&accounts, "PRAGMA user_version"), SCHEMA_VERSION);
    let mode: String = accounts
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    drop(accounts);

    let conn = Connection::open(dir.path().join("accounts.db")).unwrap();
    conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    drop(conn);
    assert!(matches!(
        Accounts::open(dir.path()),
        Err(Error::SchemaVersion(v)) if v == SCHEMA_VERSION + 1
    ));
}

#[cfg(unix)]
#[test]
fn the_database_is_private_to_its_owner() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _accounts) = open();
    let mode = std::fs::metadata(dir.path().join("accounts.db"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_version_one_database_gains_the_adoption_flag_without_losing_anything() {
    let dir = tempfile::tempdir().unwrap();
    {
        let accounts = Accounts::open(dir.path()).unwrap();
        add(&accounts, "ann", Role::Admin);
        let conn = accounts.conn();
        conn.execute_batch(BACK_TO_9).unwrap();
        conn.execute_batch(BACK_TO_7).unwrap();
        conn.execute_batch("DROP TABLE meta; DROP TABLE device_sync; DROP TABLE devices;
             DROP TABLE device_profile; DROP TABLE device_wallpaper; DROP TABLE access_token;
             PRAGMA user_version = 1;")
            .unwrap();
    }
    let accounts = Accounts::open(dir.path()).unwrap();
    assert_eq!(rows(&accounts, "PRAGMA user_version"), SCHEMA_VERSION);
    assert_eq!(accounts.count().unwrap(), 1);
    assert!(!accounts.adopted().unwrap());
    accounts.mark_adopted().unwrap();
    assert!(accounts.adopted().unwrap());
}

#[test]
fn a_version_two_database_gains_devices_without_losing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let ann = {
        let accounts = Accounts::open(dir.path()).unwrap();
        let ann = add(&accounts, "ann", Role::Admin);
        accounts.mark_adopted().unwrap();
        let conn = accounts.conn();
        conn.execute_batch(BACK_TO_9).unwrap();
        conn.execute_batch(BACK_TO_7).unwrap();
        conn.execute_batch("DROP TABLE device_sync; DROP TABLE devices; DROP TABLE device_profile;
             DROP TABLE device_wallpaper; DROP TABLE access_token; PRAGMA user_version = 2;")
            .unwrap();
        ann
    };
    let accounts = Accounts::open(dir.path()).unwrap();
    assert_eq!(rows(&accounts, "PRAGMA user_version"), SCHEMA_VERSION);
    assert!(accounts.adopted().unwrap());
    assert!(accounts.devices(ann.id).unwrap().is_empty());
    let backup = dir.path().join("accounts.db.backup-v2");
    let old = Connection::open(&backup).unwrap();
    let version: i64 = old.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 2);
    let users: i64 = old.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap();
    assert_eq!(users, 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&backup).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    Accounts::open(dir.path()).unwrap();
    let backups = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains("backup"))
        .count();
    assert_eq!(backups, 1);
    accounts
        .add_device(ann.id, "Kindle", DeviceKind::Kindle)
        .unwrap();
}

#[test]
fn adoption_is_remembered_across_reopens_and_goes_to_the_first_enabled_admin() {
    let dir = tempfile::tempdir().unwrap();
    {
        let accounts = Accounts::open(dir.path()).unwrap();
        assert!(!accounts.adopted().unwrap());
        assert!(accounts.adopter().unwrap().is_none());
        add(&accounts, "mem", Role::Member);
        assert!(accounts.adopter().unwrap().is_none());
        let off = add(&accounts, "off", Role::Admin);
        let on = add(&accounts, "on", Role::Admin);
        add(&accounts, "later", Role::Admin);
        accounts
            .update(
                off.id,
                Patch {
                    disabled: Some(true),
                    ..Patch::default()
                },
            )
            .unwrap();
        assert_eq!(accounts.adopter().unwrap().unwrap().id, on.id);
        accounts.mark_adopted().unwrap();
        accounts.mark_adopted().unwrap();
    }
    let accounts = Accounts::open(dir.path()).unwrap();
    assert!(accounts.adopted().unwrap());
}

#[test]
fn a_user_keeps_at_most_twenty_sessions_and_the_least_recently_seen_go_first() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let theirs = accounts.begin(ann.id, "ann", T0).unwrap();
    let tokens: Vec<String> = (0..20)
        .map(|i| accounts.begin(bob.id, "bob", T0 + i).unwrap())
        .collect();
    let live = |user: i64| {
        rows(
            &accounts,
            &format!("SELECT COUNT(*) FROM sessions WHERE user_id = {user}"),
        )
    };
    assert_eq!(live(bob.id), 20);
    assert!(
        accounts
            .resolve(&tokens[0], T0 + 5 * MINUTE)
            .unwrap()
            .unwrap()
            .touched
    );

    let newest = accounts.begin(bob.id, "bob", T0 + 10 * MINUTE).unwrap();
    assert_eq!(live(bob.id), 20);
    assert!(
        accounts
            .resolve(&newest, T0 + 10 * MINUTE)
            .unwrap()
            .is_some()
    );
    assert!(
        accounts
            .resolve(&tokens[0], T0 + 10 * MINUTE)
            .unwrap()
            .is_some()
    );
    assert!(
        accounts
            .resolve(&tokens[1], T0 + 10 * MINUTE)
            .unwrap()
            .is_none()
    );
    assert!(
        accounts
            .resolve(&tokens[2], T0 + 10 * MINUTE)
            .unwrap()
            .is_some()
    );

    for i in 0..30 {
        accounts.begin(bob.id, "bob", T0 + 20 * MINUTE + i).unwrap();
    }
    assert_eq!(live(bob.id), 20);
    assert_eq!(live(ann.id), 1);
    assert!(
        accounts
            .resolve(&theirs, T0 + 20 * MINUTE)
            .unwrap()
            .is_some()
    );
    assert!(
        accounts
            .resolve(&tokens[0], T0 + 20 * MINUTE)
            .unwrap()
            .is_none()
    );

    let (token, _) = accounts
        .login("bob", PASSWORD, "again", T0 + 30 * MINUTE)
        .unwrap()
        .unwrap();
    assert!(
        accounts
            .resolve(&token, T0 + 30 * MINUTE)
            .unwrap()
            .is_some()
    );
    assert_eq!(live(bob.id), 20);
}

#[test]
fn signing_in_drops_the_sessions_that_already_expired() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    for i in 0..5 {
        accounts.begin(ann.id, "old", T0 + i).unwrap();
    }
    accounts.begin(ann.id, "new", T0 + LIFETIME + 10).unwrap();
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM sessions"), 1);
}

#[test]
fn resetting_a_password_enables_the_user_makes_them_admin_and_ends_their_sessions() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "Bob", Role::Member);
    let token = sign_in(&accounts, &bob);
    accounts
        .update(
            bob.id,
            Patch {
                disabled: Some(true),
                ..Patch::default()
            },
        )
        .unwrap();
    sign_in(&accounts, &ann);

    let new = "a brand new passphrase";
    let reset = accounts.reset(" bob ", new, false).unwrap();
    assert_eq!(
        (reset.id, reset.role, reset.disabled, reset.has_password),
        (bob.id, Role::Admin, false, true)
    );
    assert!(accounts.resolve(&token, T0).unwrap().is_none());
    assert_eq!(
        rows(
            &accounts,
            &format!("SELECT COUNT(*) FROM sessions WHERE user_id = {}", bob.id)
        ),
        0
    );
    assert_eq!(
        rows(
            &accounts,
            &format!("SELECT COUNT(*) FROM sessions WHERE user_id = {}", ann.id)
        ),
        1
    );
    assert!(accounts.login("bob", PASSWORD, "", T0).unwrap().is_none());
    assert!(accounts.login("bob", new, "", T0).unwrap().is_some());
    assert_eq!(accounts.count().unwrap(), 2);
}

#[test]
fn resetting_needs_a_usable_password_and_only_creates_a_user_when_asked() {
    let (_dir, accounts) = open();
    assert!(matches!(
        accounts.reset("admin", PASSWORD, false),
        Err(Error::Missing)
    ));
    assert!(matches!(
        accounts.reset("admin", "short", true),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        accounts.reset("a\u{202e}b", PASSWORD, true),
        Err(Error::Invalid(_))
    ));
    assert_eq!(accounts.count().unwrap(), 0);
    let made = accounts.reset("admin", PASSWORD, true).unwrap();
    assert_eq!(
        (made.id, made.role, made.has_password),
        (1, Role::Admin, true)
    );
    assert!(accounts.login("admin", PASSWORD, "", T0).unwrap().is_some());
    let proxied = accounts
        .proxy_user("viewer", Some("nobody"))
        .unwrap()
        .unwrap();
    assert_eq!(proxied.role, Role::Member);
    let again = accounts.reset("viewer", PASSWORD, true).unwrap();
    assert_eq!((again.id, again.role), (proxied.id, Role::Admin));
    assert_eq!(accounts.count().unwrap(), 2);
}

#[test]
fn a_device_token_is_shown_once_and_only_its_hash_is_kept() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let (device, token) = accounts
        .add_device(ann.id, " Paperwhite ", DeviceKind::Kindle)
        .unwrap();
    assert_eq!(device.name, "Paperwhite");
    assert_eq!(token.len(), 29);
    assert_eq!(token.split('-').count(), 5);
    let stored: Vec<u8> = accounts
        .conn()
        .query_row("SELECT token_hash FROM devices", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored.len(), 32);
    assert!(
        !stored
            .windows(5)
            .any(|w| token.as_bytes().windows(5).any(|t| t == w))
    );
    let (_, other) = accounts
        .add_device(ann.id, "Oasis", DeviceKind::KoReader)
        .unwrap();
    assert_ne!(token, other);
    let listed = accounts.devices(ann.id).unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[1].kind, DeviceKind::KoReader);
    assert_eq!(listed[0].last_seen, None);
}

#[test]
fn a_device_token_resolves_however_it_is_typed_and_records_when_it_was_seen() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let (device, token) = accounts
        .add_device(ann.id, "Paperwhite", DeviceKind::Kindle)
        .unwrap();
    let linked = accounts.resolve_device(&token, T0).unwrap().unwrap();
    assert_eq!((linked.device.id, linked.user.id), (device.id, ann.id));
    assert_eq!(linked.device.last_seen, Some(T0));
    let typed = token.replace('-', " ").to_lowercase();
    assert!(accounts.resolve_device(&typed, T0 + 1).unwrap().is_some());
    assert_eq!(accounts.devices(ann.id).unwrap()[0].last_seen, Some(T0));
    accounts.resolve_device(&token, T0 + MINUTE).unwrap();
    assert_eq!(
        accounts.devices(ann.id).unwrap()[0].last_seen,
        Some(T0 + MINUTE)
    );
    for wrong in [
        "",
        "AAAAA",
        &token[1..],
        &format!("{token}A"),
        &"1".repeat(25),
    ] {
        assert!(
            accounts.resolve_device(wrong, T0).unwrap().is_none(),
            "{wrong}"
        );
    }
    let session = sign_in(&accounts, &ann);
    assert!(accounts.resolve_device(&session, T0).unwrap().is_none());
    assert!(accounts.resolve(&token, T0).unwrap().is_none());
}

#[test]
fn a_device_stops_working_when_removed_or_when_its_owner_is_disabled_or_deleted() {
    let (_dir, accounts) = open();
    add(&accounts, "admin", Role::Admin);
    let ann = add(&accounts, "ann", Role::Member);
    let bob = add(&accounts, "bob", Role::Member);
    let (first, one) = accounts
        .add_device(ann.id, "One", DeviceKind::Kindle)
        .unwrap();
    let (_, two) = accounts
        .add_device(ann.id, "Two", DeviceKind::Kindle)
        .unwrap();
    assert!(!accounts.remove_device(bob.id, first.id).unwrap());
    assert!(accounts.resolve_device(&one, T0).unwrap().is_some());
    assert!(accounts.remove_device(ann.id, first.id).unwrap());
    assert!(accounts.resolve_device(&one, T0).unwrap().is_none());
    let off = Patch {
        disabled: Some(true),
        ..Patch::default()
    };
    accounts.update(ann.id, off).unwrap();
    assert!(accounts.resolve_device(&two, T0).unwrap().is_none());
    let on = Patch {
        disabled: Some(false),
        ..Patch::default()
    };
    accounts.update(ann.id, on).unwrap();
    assert!(accounts.resolve_device(&two, T0).unwrap().is_some());
    accounts.delete(ann.id).unwrap();
    assert!(accounts.resolve_device(&two, T0).unwrap().is_none());
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM devices"), 0);
}

#[test]
fn devices_need_a_name_an_owner_and_room() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let unnamed = accounts.add_device(ann.id, "  ", DeviceKind::Kindle);
    assert!(matches!(unnamed, Err(Error::Invalid(_))));
    let orphan = accounts.add_device(99, "Kindle", DeviceKind::Kindle);
    assert!(matches!(orphan, Err(Error::Missing)));
    for n in 0..MAX_DEVICES {
        accounts
            .add_device(ann.id, &format!("Kindle {n}"), DeviceKind::Kindle)
            .unwrap();
    }
    let full = accounts.add_device(ann.id, "One more", DeviceKind::Kindle);
    assert!(matches!(full, Err(Error::Conflict(_))));
}

#[test]
fn deleting_a_user_takes_their_reader_settings_and_wallpapers_along() {
    let (_dir, accounts) = open();
    add(&accounts, "ann", Role::Admin);
    let mia = add(&accounts, "mia", Role::Member);
    let (device, _) = accounts
        .add_device(mia.id, "Paperwhite", DeviceKind::KoReader)
        .unwrap();
    let profile = accounts
        .save_profile(mia.id, None, "Evening", &json!({"reading": {"night": true}}), T0)
        .unwrap();
    accounts
        .add_wallpaper(mia.id, "Lake", "image/png", b"picture", T0)
        .unwrap();
    assert!(accounts.assign_profile(mia.id, device.id, Some(profile.id)).unwrap());
    let touched = accounts.device_profile(mia.id, device.id).unwrap().unwrap();
    assert!(touched.updated >= profile.updated);

    assert!(accounts.delete_profile(mia.id, profile.id).unwrap());
    assert!(accounts.device_profile(mia.id, device.id).unwrap().is_none());
    assert_eq!(accounts.devices(mia.id).unwrap()[0].profile, None);

    accounts
        .save_profile(mia.id, None, "Morning", &json!({}), T0)
        .unwrap();
    accounts.delete(mia.id).unwrap();
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM device_profile"), 0);
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM device_wallpaper"), 0);
}

#[test]
fn access_tokens_open_only_their_own_account_until_they_expire_or_are_revoked() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let mia = add(&accounts, "mia", Role::Member);
    let scopes = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();

    let (made, token) = accounts
        .add_access_token(mia.id, "Laptop", &scopes(&["read", "send", "read"]), None, T0)
        .unwrap();
    assert!(token.starts_with(ACCESS_PREFIX));
    assert_eq!(made.scopes, ["read", "send"]);
    assert!(accounts.add_access_token(mia.id, "x", &scopes(&[]), None, T0).is_err());
    assert!(accounts.add_access_token(mia.id, "x", &scopes(&["root"]), None, T0).is_err());
    assert!(accounts.add_access_token(mia.id, "x", &scopes(&["admin"]), None, T0).is_err());
    assert!(accounts.add_access_token(ann.id, "x", &scopes(&["admin"]), None, T0).is_ok());
    assert!(accounts.add_access_token(mia.id, "x", &scopes(&["read"]), Some(T0), T0).is_err());

    let (user, found) = accounts.resolve_access_token(&token, T0 + 5).unwrap().unwrap();
    assert_eq!(user.id, mia.id);
    assert_eq!(found.id, made.id);
    assert_eq!(found.last_used, Some(T0 + 5));
    assert!(accounts.resolve_access_token("smk_nothing", T0).unwrap().is_none());
    assert!(accounts.resolve_access_token(&token[4..], T0).unwrap().is_none());
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM access_token WHERE token_hash = CAST('x' AS BLOB)"), 0);

    let (_, short) = accounts
        .add_access_token(mia.id, "Short", &scopes(&["read"]), Some(T0 + 1000), T0)
        .unwrap();
    assert!(accounts.resolve_access_token(&short, T0 + 999).unwrap().is_some());
    assert!(accounts.resolve_access_token(&short, T0 + 1000).unwrap().is_none());

    assert_eq!(accounts.access_tokens(mia.id).unwrap().len(), 2);
    assert_eq!(accounts.access_tokens(ann.id).unwrap().len(), 1);
    assert!(!accounts.delete_access_token(ann.id, made.id).unwrap());
    assert!(accounts.delete_access_token(mia.id, made.id).unwrap());
    assert!(accounts.resolve_access_token(&token, T0 + 10).unwrap().is_none());

    accounts.delete(mia.id).unwrap();
    assert!(accounts.resolve_access_token(&short, T0 + 10).unwrap().is_none());
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM access_token"), 1);
}

fn synced(at: i64) -> DeviceSync {
    DeviceSync {
        at,
        ok: true,
        manual: false,
        received: 1,
        removed: 0,
        failed: 0,
        error: None,
        detail: None,
    }
}

#[test]
fn a_device_is_renamed_by_its_owner_only_and_keeps_the_name_rules() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let mia = add(&accounts, "mia", Role::Member);
    let (device, _) = accounts
        .add_device(ann.id, "Paperwhite", DeviceKind::KoReader)
        .unwrap();
    assert!(!accounts.rename_device(mia.id, device.id, "Mine").unwrap());
    assert!(!accounts.rename_device(ann.id, device.id + 1, "Mine").unwrap());
    for bad in ["", "  ", "a\u{202e}b"] {
        assert!(matches!(
            accounts.rename_device(ann.id, device.id, bad),
            Err(Error::Invalid(_))
        ));
    }
    assert!(accounts.rename_device(ann.id, device.id, " Bedside ").unwrap());
    assert_eq!(accounts.devices(ann.id).unwrap()[0].name, "Bedside");
}

#[test]
fn a_new_token_replaces_the_old_one_and_nothing_else() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let mia = add(&accounts, "mia", Role::Member);
    let (device, old) = accounts
        .add_device(ann.id, "Paperwhite", DeviceKind::KoReader)
        .unwrap();
    let profile = accounts
        .save_profile(ann.id, None, "Evening", &json!({}), T0)
        .unwrap();
    assert!(accounts.assign_profile(ann.id, device.id, Some(profile.id)).unwrap());
    accounts.set_device_state(ann.id, device.id, &json!({"battery": 5}), T0).unwrap();
    accounts.add_syncs(ann.id, device.id, &[synced(T0)], T0).unwrap();
    accounts.resolve_device(&old, T0).unwrap();
    let before = accounts.devices(ann.id).unwrap();

    assert!(accounts.renew_device_token(mia.id, device.id).unwrap().is_none());
    assert!(accounts.resolve_device(&old, T0).unwrap().is_some());
    let (renewed, token) = accounts.renew_device_token(ann.id, device.id).unwrap().unwrap();
    assert_eq!(renewed, before[0]);
    assert_ne!(token, old);
    assert_eq!(token.len(), 29);
    assert!(accounts.resolve_device(&old, T0).unwrap().is_none());
    assert_eq!(
        accounts.resolve_device(&token, T0).unwrap().unwrap().device.id,
        device.id
    );
    assert_eq!(accounts.devices(ann.id).unwrap(), before);
    assert_eq!(accounts.syncs(ann.id, device.id).unwrap().unwrap().len(), 1);
}

#[test]
fn sync_reports_are_cleaned_clamped_and_only_the_newest_thirty_are_kept() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let mia = add(&accounts, "mia", Role::Member);
    let (device, _) = accounts
        .add_device(ann.id, "One", DeviceKind::KoReader)
        .unwrap();
    let (other, _) = accounts
        .add_device(ann.id, "Two", DeviceKind::KoReader)
        .unwrap();
    assert!(!accounts.add_syncs(mia.id, device.id, &[synced(T0)], T0).unwrap());
    assert!(accounts.syncs(mia.id, device.id).unwrap().is_none());
    assert_eq!(accounts.syncs(ann.id, device.id).unwrap(), Some(Vec::new()));
    assert!(accounts.add_syncs(ann.id, device.id, &vec![synced(T0); 31], T0).is_err());

    let mut broken = synced(T0 - MINUTE);
    broken.ok = false;
    broken.manual = true;
    broken.error = Some(format!(" no\nnetwork {}", "é".repeat(400)));
    let mut silent = synced(T0 - 2 * MINUTE);
    silent.error = Some(" \n ".into());
    let sent = [
        broken,
        silent,
        synced(T0 + MINUTE),
        synced(1_500_000_000_000),
        synced(-5),
    ];
    assert!(accounts.add_syncs(ann.id, device.id, &sent, T0).unwrap());
    let kept = accounts.syncs(ann.id, device.id).unwrap().unwrap();
    assert_eq!(
        kept.iter().map(|s| s.at).collect::<Vec<_>>(),
        [T0, T0 - 1, T0 - 2, T0 - MINUTE, T0 - 2 * MINUTE]
    );
    let error = kept[3].error.as_deref().unwrap();
    assert!(error.starts_with("no network é"), "{error}");
    assert_eq!(error.chars().count(), 300);
    assert!(!kept[3].ok && kept[3].manual);
    assert_eq!(kept[4].error, None);
    let resent = [synced(T0 - MINUTE), synced(T0 - 2 * MINUTE)];
    assert!(accounts.add_syncs(ann.id, device.id, &resent, T0 + MINUTE).unwrap());
    assert_eq!(accounts.syncs(ann.id, device.id).unwrap(), Some(kept.clone()));
    let linked = DeviceStore::devices(&accounts, ann.id).unwrap();
    assert_eq!(linked[0].last_sync, Some(kept[0].clone()));
    assert_eq!(linked[1].last_sync, None);

    let many: Vec<DeviceSync> = (0..30).map(|n| synced(T0 - 60 * MINUTE + n)).collect();
    accounts.add_syncs(ann.id, other.id, &many, T0).unwrap();
    accounts.add_syncs(ann.id, other.id, &[synced(T0)], T0).unwrap();
    let kept = accounts.syncs(ann.id, other.id).unwrap().unwrap();
    assert_eq!(kept.len(), 30);
    assert_eq!(kept[0].at, T0);
    assert_eq!(kept[29].at, T0 - 60 * MINUTE + 1);
    assert_eq!(accounts.syncs(ann.id, device.id).unwrap().unwrap().len(), 5);

    assert!(accounts.remove_device(ann.id, other.id).unwrap());
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM device_sync"), 5);
}

#[test]
fn a_wrong_clock_keeps_every_report_in_its_order() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let device = |name: &str| {
        accounts
            .add_device(ann.id, name, DeviceKind::KoReader)
            .unwrap()
            .0
            .id
    };
    let told = |at: i64, received: i64| {
        let mut sync = synced(at);
        sync.received = received;
        sync
    };
    let kept = |id: i64| -> Vec<(i64, i64)> {
        accounts
            .syncs(ann.id, id)
            .unwrap()
            .unwrap()
            .iter()
            .map(|s| (s.at, s.received))
            .collect()
    };

    let ahead = device("Ahead");
    accounts
        .add_syncs(ann.id, ahead, &[told(T0, 1)], T0)
        .unwrap();
    accounts
        .add_syncs(ann.id, ahead, &[told(T0 + MINUTE, 2), told(0, 3)], T0)
        .unwrap();
    assert_eq!(kept(ahead), [(T0, 1), (T0 - 1, 3), (T0 - 2, 2)]);

    let set = device("Set since");
    let sent = [told(0, 1), told(T0 - MINUTE, 2), told(0, 3)];
    accounts.add_syncs(ann.id, set, &sent, T0).unwrap();
    assert_eq!(
        kept(set),
        [(T0, 3), (T0 - MINUTE, 2), (T0 - MINUTE - 1, 1)]
    );
}

#[test]
fn a_version_six_database_gains_sync_reports_without_losing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let (ann, token) = {
        let accounts = Accounts::open(dir.path()).unwrap();
        let ann = add(&accounts, "ann", Role::Admin);
        let (_, token) = accounts
            .add_device(ann.id, "Paperwhite", DeviceKind::KoReader)
            .unwrap();
        accounts.conn().execute_batch(BACK_TO_9).unwrap();
        accounts.conn().execute_batch(BACK_TO_7).unwrap();
        accounts
            .conn()
            .execute_batch("DROP TABLE device_sync; PRAGMA user_version = 6;")
            .unwrap();
        (ann, token)
    };
    let accounts = Accounts::open(dir.path()).unwrap();
    assert_eq!(rows(&accounts, "PRAGMA user_version"), SCHEMA_VERSION);
    let device = accounts.resolve_device(&token, T0).unwrap().unwrap().device;
    assert_eq!(device.name, "Paperwhite");
    assert!(accounts.add_syncs(ann.id, device.id, &[synced(T0)], T0).unwrap());
    assert_eq!(accounts.syncs(ann.id, device.id).unwrap().unwrap().len(), 1);
    let old = Connection::open(dir.path().join("accounts.db.backup-v6")).unwrap();
    let version: i64 = old.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 6);
}

fn capture<'a>(kind: &'a str, data: &'a [u8]) -> Capture<'a> {
    Capture {
        kind,
        mime: "image/png",
        width: 1236,
        height: 1648,
        data,
    }
}

fn filled(accounts: &Accounts, user: i64, device: i64) {
    assert!(
        accounts
            .set_device_look(user, device, &json!({"fonts": ["Noto Serif"]}), T0)
            .unwrap()
    );
    assert!(
        accounts
            .set_device_screen(user, device, capture("sleep", b"asleep"), T0)
            .unwrap()
    );
    assert!(
        accounts
            .set_device_catalogue(user, device, Some("v1"), &json!([{"name": "A"}]), T0)
            .unwrap()
    );
}

fn kept(accounts: &Accounts) -> [i64; 3] {
    ["device_look", "device_screen", "device_catalogue"]
        .map(|table| rows(accounts, &format!("SELECT COUNT(*) FROM {table}")))
}

#[test]
fn a_devices_look_screens_and_catalogue_keep_only_the_latest() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let (device, _) = accounts
        .add_device(ann.id, "Paperwhite", DeviceKind::KoReader)
        .unwrap();
    assert_eq!(accounts.device_look(ann.id, device.id).unwrap(), None);
    assert!(
        accounts
            .device_screens(ann.id, device.id)
            .unwrap()
            .is_empty()
    );
    assert_eq!(accounts.device_catalogue(ann.id, device.id).unwrap(), None);
    filled(&accounts, ann.id, device.id);
    assert!(
        accounts
            .set_device_look(ann.id, device.id, &json!({"fonts": []}), T0 + 1)
            .unwrap()
    );
    assert!(
        accounts
            .set_device_screen(ann.id, device.id, capture("sleep", b"awake"), T0 + 1)
            .unwrap()
    );
    assert!(
        accounts
            .set_device_screen(ann.id, device.id, capture("browser", b"files"), T0 + 2)
            .unwrap()
    );
    assert!(
        accounts
            .set_device_catalogue(ann.id, device.id, None, &json!([]), T0 + 1)
            .unwrap()
    );
    assert_eq!(kept(&accounts), [1, 2, 1]);
    assert_eq!(
        accounts.device_look(ann.id, device.id).unwrap(),
        Some((r#"{"fonts":[]}"#.to_string(), T0 + 1))
    );
    assert_eq!(
        accounts.device_catalogue(ann.id, device.id).unwrap(),
        Some((None, "[]".to_string()))
    );
    let screens = accounts.device_screens(ann.id, device.id).unwrap();
    let kinds: Vec<&str> = screens.iter().map(|s| s.kind.as_str()).collect();
    assert_eq!(kinds, ["browser", "sleep"]);
    let (screen, data) = accounts
        .device_screen(ann.id, device.id, "sleep")
        .unwrap()
        .unwrap();
    assert_eq!(data, b"awake");
    assert_eq!(
        (screen.mime.as_str(), screen.width, screen.height, screen.at),
        ("image/png", 1236, 1648, T0 + 1)
    );
    assert_eq!(screen.sha256, hex(digest(&SHA256, b"awake").as_ref()));
    for (kind, sha256, known) in [
        ("sleep", screen.sha256.as_str(), true),
        ("browser", screen.sha256.as_str(), false),
        ("sleep", "0000", false),
        ("page", screen.sha256.as_str(), false),
    ] {
        let found = accounts
            .confirm_device_screen(ann.id, device.id, kind, sha256, T0 + 9)
            .unwrap();
        assert_eq!(found, known, "{kind} {sha256}");
    }
    let screens = accounts.device_screens(ann.id, device.id).unwrap();
    let times: Vec<i64> = screens.iter().map(|s| s.at).collect();
    assert_eq!(times, [T0 + 2, T0 + 9]);
    assert_eq!(
        accounts.device_screen(ann.id, device.id, "page").unwrap(),
        None
    );

    let large = vec![0; MAX_SCREEN + 1];
    for refused in [
        capture("sleep", b""),
        capture("sleep", &large),
        capture("cover", b"picture"),
    ] {
        let answer = accounts.set_device_screen(ann.id, device.id, refused, T0);
        assert!(matches!(answer, Err(Error::Invalid(_))), "{}", refused.kind);
    }
    assert!(
        accounts
            .set_device_screen(ann.id, device.id, capture("page", &large[1..]), T0)
            .unwrap()
    );

    assert!(accounts.forget_device_look(ann.id, device.id).unwrap());
    assert!(accounts.forget_device_look(ann.id, device.id).unwrap());
    assert_eq!(kept(&accounts), [0, 0, 0]);
}

#[test]
fn a_devices_look_is_reached_only_by_its_owner() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let mia = add(&accounts, "mia", Role::Member);
    let (anns, _) = accounts
        .add_device(ann.id, "Paperwhite", DeviceKind::KoReader)
        .unwrap();
    let (mias, _) = accounts
        .add_device(mia.id, "Kobo", DeviceKind::KoReader)
        .unwrap();
    filled(&accounts, ann.id, anns.id);

    for (user, device) in [(mia.id, anns.id), (ann.id, mias.id), (ann.id, mias.id + 1)] {
        assert!(!accounts.owns_device(user, device).unwrap());
        assert!(
            !accounts
                .set_device_look(user, device, &json!({}), T0)
                .unwrap()
        );
        assert!(
            !accounts
                .set_device_screen(user, device, capture("page", b"x"), T0)
                .unwrap()
        );
        assert!(
            !accounts
                .set_device_catalogue(user, device, None, &json!([]), T0)
                .unwrap()
        );
        assert_eq!(accounts.device_look(user, device).unwrap(), None);
        assert!(accounts.device_screens(user, device).unwrap().is_empty());
        assert_eq!(accounts.device_screen(user, device, "sleep").unwrap(), None);
        let sha256 = hex(digest(&SHA256, b"asleep").as_ref());
        assert!(
            !accounts
                .confirm_device_screen(user, device, "sleep", &sha256, T0 + 9)
                .unwrap()
        );
        assert_eq!(accounts.device_catalogue(user, device).unwrap(), None);
        assert!(!accounts.forget_device_look(user, device).unwrap());
    }
    assert!(accounts.owns_device(ann.id, anns.id).unwrap());
    assert_eq!(accounts.device_screens(ann.id, anns.id).unwrap()[0].at, T0);
    assert_eq!(kept(&accounts), [1, 1, 1]);
}

#[test]
fn a_devices_look_survives_a_new_token_and_goes_with_the_device_or_its_owner() {
    let (_dir, accounts) = open();
    add(&accounts, "ann", Role::Admin);
    let mia = add(&accounts, "mia", Role::Member);
    let (first, _) = accounts
        .add_device(mia.id, "Paperwhite", DeviceKind::KoReader)
        .unwrap();
    let (second, _) = accounts
        .add_device(mia.id, "Kobo", DeviceKind::KoReader)
        .unwrap();
    filled(&accounts, mia.id, first.id);
    filled(&accounts, mia.id, second.id);

    accounts
        .renew_device_token(mia.id, first.id)
        .unwrap()
        .unwrap();
    assert_eq!(kept(&accounts), [2, 2, 2]);
    assert!(accounts.remove_device(mia.id, first.id).unwrap());
    assert_eq!(kept(&accounts), [1, 1, 1]);
    accounts.delete(mia.id).unwrap();
    assert_eq!(kept(&accounts), [0, 0, 0]);
}

#[test]
fn a_version_seven_database_gains_device_looks_without_losing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let (ann, token, profile) = {
        let accounts = Accounts::open(dir.path()).unwrap();
        let ann = add(&accounts, "ann", Role::Admin);
        let (device, token) = accounts
            .add_device(ann.id, "Paperwhite", DeviceKind::KoReader)
            .unwrap();
        let profile = accounts
            .save_profile(
                ann.id,
                None,
                "Evening",
                &json!({"reading": {"night": true}}),
                T0,
            )
            .unwrap();
        assert!(
            accounts
                .assign_profile(ann.id, device.id, Some(profile.id))
                .unwrap()
        );
        assert!(
            accounts
                .add_syncs(ann.id, device.id, &[synced(T0)], T0)
                .unwrap()
        );
        accounts
            .add_wallpaper(ann.id, "Lake", "image/png", b"picture", T0)
            .unwrap();
        accounts.conn().execute_batch(BACK_TO_9).unwrap();
        accounts.conn().execute_batch(BACK_TO_7).unwrap();
        accounts
            .conn()
            .execute_batch("PRAGMA user_version = 7;")
            .unwrap();
        (ann, token, profile)
    };
    let accounts = Accounts::open(dir.path()).unwrap();
    assert_eq!(rows(&accounts, "PRAGMA user_version"), SCHEMA_VERSION);
    let device = accounts.resolve_device(&token, T0).unwrap().unwrap().device;
    assert_eq!(device.name, "Paperwhite");
    assert_eq!(device.profile, Some(profile.id));
    assert_eq!(accounts.syncs(ann.id, device.id).unwrap().unwrap().len(), 1);
    assert_eq!(accounts.wallpapers(ann.id).unwrap().len(), 1);
    assert_eq!(accounts.device_look(ann.id, device.id).unwrap(), None);
    filled(&accounts, ann.id, device.id);
    assert_eq!(kept(&accounts), [1, 1, 1]);
    let old = Connection::open(dir.path().join("accounts.db.backup-v7")).unwrap();
    let version: i64 = old
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 7);
}

fn crash(at: i64) -> Crash {
    Crash {
        at,
        started: Some(at - MINUTE),
        step: Some("Sync: files".into()),
        log: Some("segfault".into()),
    }
}

#[test]
fn a_version_eight_database_gains_logs_and_keeps_its_syncs() {
    let dir = tempfile::tempdir().unwrap();
    let (ann, token) = {
        let accounts = Accounts::open(dir.path()).unwrap();
        let ann = add(&accounts, "ann", Role::Admin);
        let (device, token) = accounts
            .add_device(ann.id, "Paperwhite", DeviceKind::KoReader)
            .unwrap();
        accounts
            .add_syncs(ann.id, device.id, &[synced(T0)], T0)
            .unwrap();
        filled(&accounts, ann.id, device.id);
        accounts.conn().execute_batch(BACK_TO_9).unwrap();
        accounts
            .conn()
            .execute_batch(
                "DROP TABLE device_log; DROP TABLE device_crash;
                 ALTER TABLE device_sync DROP COLUMN detail; PRAGMA user_version = 8;",
            )
            .unwrap();
        (ann, token)
    };
    let accounts = Accounts::open(dir.path()).unwrap();
    assert_eq!(rows(&accounts, "PRAGMA user_version"), SCHEMA_VERSION);
    let device = accounts.resolve_device(&token, T0).unwrap().unwrap().device;
    assert_eq!(
        accounts.syncs(ann.id, device.id).unwrap(),
        Some(vec![synced(T0)])
    );
    assert_eq!(kept(&accounts), [1, 1, 1]);
    assert_eq!(
        accounts.device_log(ann.id, device.id).unwrap(),
        Some(DeviceLog::default())
    );
    assert!(dir.path().join("accounts.db.backup-v8").is_file());
}

#[test]
fn sync_details_are_kept_unless_they_are_huge_and_stay_out_of_the_status() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let (device, _) = accounts
        .add_device(ann.id, "Reader", DeviceKind::KoReader)
        .unwrap();
    let mut told = synced(T0);
    told.detail = Some(serde_json::json!({"ms": 1200, "steps": []}));
    let mut huge = synced(T0 - MINUTE);
    huge.detail = Some(serde_json::json!({"ms": "x".repeat(MAX_SYNC_DETAIL)}));
    accounts
        .add_syncs(ann.id, device.id, &[told.clone(), huge], T0)
        .unwrap();
    assert_eq!(
        accounts.syncs(ann.id, device.id).unwrap(),
        Some(vec![told, synced(T0 - MINUTE)])
    );
    let linked = DeviceStore::devices(&accounts, ann.id).unwrap();
    assert_eq!(linked[0].last_sync, Some(synced(T0)));
}

#[test]
fn device_logs_keep_what_is_not_sent_again_and_the_newest_crashes() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Member);
    let mia = add(&accounts, "mia", Role::Member);
    let (device, _) = accounts
        .add_device(ann.id, "Reader", DeviceKind::KoReader)
        .unwrap();
    let last_crash =
        || DeviceStore::devices(&accounts, ann.id).unwrap()[0].last_crash;
    let add = |user: &User, koreader, plugin, crashes: &[Crash], now| {
        accounts.add_device_log(user.id, device.id, koreader, plugin, crashes, now)
    };
    let shown = || accounts.device_log(ann.id, device.id).unwrap().unwrap();

    assert_eq!(shown(), DeviceLog::default());
    assert_eq!(last_crash(), None);
    assert!(add(&ann, Some("core"), Some("steps"), &[], T0).unwrap());
    assert!(add(&ann, None, Some("more steps"), &[crash(T0), crash(T0)], T0 + 1).unwrap());
    assert_eq!(
        shown(),
        DeviceLog {
            koreader: Some("core".into()),
            plugin: Some("more steps".into()),
            at: Some(T0 + 1),
            crashes: vec![crash(T0)],
        }
    );
    assert_eq!(last_crash(), Some(T0));

    let many: Vec<Crash> = (1..=12).map(|n| crash(T0 + n * MINUTE)).collect();
    assert!(add(&ann, None, None, &many, T0 + 60 * MINUTE).unwrap());
    let kept = shown().crashes;
    assert_eq!(kept.len(), MAX_CRASHES);
    assert_eq!(kept[0].at, T0 + 12 * MINUTE);
    assert_eq!(kept[9].at, T0 + 3 * MINUTE);
    assert!(add(&ann, None, None, &[crash(T0 + 900 * MINUTE)], T0 + 90 * MINUTE).unwrap());
    assert_eq!(last_crash(), Some(T0 + 90 * MINUTE));

    let long = "x".repeat(MAX_LOG + 1);
    let mut long_crash = crash(T0);
    long_crash.log = Some(long.clone());
    assert!(add(&ann, Some(&long), None, &[], T0).is_err());
    assert!(add(&ann, None, Some(&long), &[], T0).is_err());
    assert!(add(&ann, None, None, &[long_crash], T0).is_err());

    assert!(!add(&mia, Some("mine"), None, &[], T0).unwrap());
    assert_eq!(accounts.device_log(mia.id, device.id).unwrap(), None);
    assert!(!accounts.forget_device_log(mia.id, device.id).unwrap());
    assert_eq!(shown().koreader.as_deref(), Some("core"));

    assert!(accounts.forget_device_log(ann.id, device.id).unwrap());
    assert_eq!(shown(), DeviceLog::default());
    assert_eq!(last_crash(), None);
    add(&ann, Some("core"), None, &[crash(T0)], T0).unwrap();
    assert!(accounts.remove_device(ann.id, device.id).unwrap());
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM device_log"), 0);
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM device_crash"), 0);
}

fn secret(accounts: &Accounts, user: i64) -> Vec<u8> {
    accounts
        .conn()
        .query_row("SELECT secret FROM totp WHERE user_id = ?1", [user], |r| {
            r.get(0)
        })
        .unwrap()
}

fn with_totp(accounts: &Accounts, user: i64) -> (Vec<u8>, Vec<String>) {
    accounts.start_totp(user).unwrap();
    let secret = secret(accounts, user);
    let before = T0 - MINUTE;
    let codes = accounts
        .confirm_totp(user, &totp_code(&secret, before), before)
        .unwrap()
        .unwrap();
    (secret, codes)
}

#[test]
fn codes_match_the_examples_of_the_standard() {
    let secret = b"12345678901234567890";
    for (seconds, code) in [
        (59, "287082"),
        (1_111_111_109, "081804"),
        (1_111_111_111, "050471"),
        (1_234_567_890, "005924"),
        (2_000_000_000, "279037"),
        (20_000_000_000, "353130"),
    ] {
        assert_eq!(totp_code(secret, seconds * 1000), code);
    }
    for (bytes, text) in [
        ("", ""),
        ("f", "MY"),
        ("fo", "MZXQ"),
        ("foo", "MZXW6"),
        ("foob", "MZXW6YQ"),
        ("fooba", "MZXW6YTB"),
        ("foobar", "MZXW6YTBOI"),
    ] {
        assert_eq!(base32(bytes.as_bytes()), text);
    }
}

#[test]
fn an_authenticator_app_counts_only_after_a_right_code() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let first = accounts.start_totp(ann.id).unwrap();
    assert_eq!(first.len(), 32);
    assert_eq!(first, base32(&secret(&accounts, ann.id)));
    assert_eq!(accounts.factors(ann.id).unwrap(), Factors::default());
    assert_eq!(
        accounts.enter("ann", PASSWORD, None, T0).unwrap(),
        Entry::Open(ann.clone())
    );
    assert!(accounts.renew_recovery_codes(ann.id).is_err());

    assert_ne!(accounts.start_totp(ann.id).unwrap(), first);
    let secret = secret(&accounts, ann.id);
    let old = totp_code(&secret, T0 - 5 * MINUTE);
    assert_eq!(accounts.confirm_totp(ann.id, &old, T0).unwrap(), None);
    assert_eq!(accounts.confirm_totp(ann.id, "", T0).unwrap(), None);
    let code = totp_code(&secret, T0);
    let codes = accounts.confirm_totp(ann.id, &code, T0).unwrap().unwrap();
    assert_eq!(codes.len(), RECOVERY_CODES);
    assert_eq!(
        accounts.factors(ann.id).unwrap(),
        Factors {
            totp: true,
            recovery_codes: 10,
            passkeys: 0
        }
    );
    assert!(accounts.start_totp(ann.id).is_err(), "it is on already");
    assert!(accounts.confirm_totp(ann.id, &code, T0).is_err());
    let enter = |code| accounts.enter("ann", PASSWORD, code, T0).unwrap();
    assert_eq!(enter(None), Entry::NeedsCode);
    assert_eq!(enter(Some(" ")), Entry::NeedsCode);
    assert_eq!(enter(Some(&code)), Entry::UsedCode);

    accounts.remove_totp(ann.id).unwrap();
    assert_eq!(enter(None), Entry::Open(ann.clone()));
    assert_eq!(accounts.factors(ann.id).unwrap(), Factors::default());
}

#[test]
fn a_code_works_once_and_a_little_early_or_late() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let (secret, _) = with_totp(&accounts, ann.id);
    let enter = |code: String, at| accounts.enter("ann", PASSWORD, Some(&code), at).unwrap();
    let half = MINUTE / 2;
    let late = totp_code(&secret, T0 - half);
    assert_eq!(
        accounts
            .enter("ann", "wrong password!", Some(&late), T0)
            .unwrap(),
        Entry::Refused
    );
    let spaced = format!("{} {}", &late[..3], &late[3..]);
    assert_eq!(enter(spaced, T0), Entry::Open(ann.clone()));
    assert_eq!(enter(late, T0), Entry::UsedCode);
    assert_eq!(enter(totp_code(&secret, T0 + half), T0), Entry::Open(ann));
    assert_eq!(
        enter(totp_code(&secret, T0), T0),
        Entry::UsedCode,
        "a newer code was used already"
    );
    assert_eq!(
        enter(totp_code(&secret, T0 + 2 * MINUTE), T0),
        Entry::WrongCode
    );
}

#[test]
fn wrong_codes_lock_longer_and_longer_but_not_for_a_recovery_code() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let (secret, codes) = with_totp(&accounts, ann.id);
    let wrong = totp_code(&secret, T0 + 30 * MINUTE);
    let enter = |code: &str, at| accounts.enter("ann", PASSWORD, Some(code), at).unwrap();
    for _ in 0..5 {
        assert_eq!(enter(&wrong, T0), Entry::WrongCode);
    }
    let right = totp_code(&secret, T0);
    assert_eq!(enter(&right, T0), Entry::Locked(MINUTE / 2));
    assert_eq!(enter(&right, T0 + 1000), Entry::Locked(MINUTE / 2 - 1000));
    assert_eq!(
        accounts.enter("ann", PASSWORD, None, T0).unwrap(),
        Entry::NeedsCode
    );

    let mut at = T0;
    let mut waits = Vec::new();
    for _ in 0..10 {
        let Entry::Locked(wait) = enter("000", at) else {
            panic!("there is a lock");
        };
        waits.push(wait / 1000);
        at += wait;
        assert_eq!(enter("000", at), Entry::WrongCode);
    }
    assert_eq!(
        waits,
        [30, 60, 120, 240, 480, 960, 1920, 3600, 3600, 3600]
    );
    assert!(matches!(enter(&codes[0], at), Entry::Open(_)));
    let right = totp_code(&secret, at);
    assert!(matches!(enter(&right, at), Entry::Open(_)), "it is unlocked");
}

#[test]
fn a_recovery_code_works_once_however_it_is_typed() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let (_, codes) = with_totp(&accounts, ann.id);
    let (_, others) = with_totp(&accounts, bob.id);
    let enter = |code: &str| accounts.enter("ann", PASSWORD, Some(code), T0).unwrap();
    assert_eq!(codes[0].len(), 14);
    let plain = codes[0].replace('-', "").to_lowercase();
    assert_eq!(enter(&others[0]), Entry::WrongCode);
    assert_eq!(enter(&plain), Entry::Open(ann.clone()));
    assert_eq!(enter(&codes[0]), Entry::WrongCode);
    assert_eq!(enter(&codes[1]), Entry::Open(ann.clone()));
    assert_eq!(accounts.factors(ann.id).unwrap().recovery_codes, 8);
    let fresh = accounts.renew_recovery_codes(ann.id).unwrap();
    assert_eq!(accounts.factors(ann.id).unwrap().recovery_codes, 10);
    assert_eq!(enter(&codes[2]), Entry::WrongCode);
    assert_eq!(enter(&fresh[0]), Entry::Open(ann));
    let stored: Vec<u8> = accounts
        .conn()
        .query_row("SELECT code_hash FROM recovery_code LIMIT 1", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(stored.len(), 32, "only a hash is kept");
}

#[test]
fn an_audiobook_app_sends_the_code_behind_the_password() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let enter = |password: &str| {
        accounts
            .player_login("ann", password, "Prologue", T0)
            .unwrap()
            .map(|(user, _)| user)
    };
    assert_eq!(enter(PASSWORD), Some(ann.clone()));
    assert_eq!(enter(&format!("{PASSWORD}123456")), None);
    let (secret, _) = with_totp(&accounts, ann.id);
    assert_eq!(enter(PASSWORD), None);
    let right = format!("{PASSWORD}{}", totp_code(&secret, T0));
    assert_eq!(enter(&right), Some(ann));
    assert_eq!(enter(&right), None, "a code works once");
    assert_eq!(enter("123456"), None);
    assert_eq!(enter("ééé"), None);
}

#[test]
fn passkeys_belong_to_one_account_and_go_with_it() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let handle = accounts.handle(bob.id).unwrap();
    assert_eq!(accounts.handle(bob.id).unwrap(), handle);
    assert_ne!(accounts.handle(ann.id).unwrap(), handle);
    assert!(accounts.handle(99).is_err());

    let site = "books.example.com";
    let phone = accounts
        .add_passkey(bob.id, " Phone ", site, b"one", "{}", T0)
        .unwrap();
    assert_eq!((phone.name.as_str(), phone.last_used), ("Phone", None));
    let again = accounts.add_passkey(ann.id, "Mine", site, b"one", "{}", T0);
    assert!(matches!(again, Err(Error::Conflict(_))));
    accounts
        .add_passkey(bob.id, "Old", "old.example.com", b"two", "{}", T0)
        .unwrap();
    assert_eq!(accounts.credential_ids(bob.id, site).unwrap(), [b"one"]);
    assert_eq!(accounts.factors(bob.id).unwrap().passkeys, 2);

    let found = accounts.present(b"one").unwrap().unwrap();
    assert_eq!((found.id, found.handle), (phone.id, handle));
    assert_eq!((&found.user, found.site.as_str()), (&bob, site));
    assert!(accounts.present(b"three").unwrap().is_none());
    assert!(accounts.used_passkey(phone.id, "{\"n\":1}", T0 + 1).unwrap());
    let used = accounts.present(b"one").unwrap().unwrap();
    assert_eq!(used.credential, "{\"n\":1}");
    assert_eq!(accounts.passkeys(bob.id).unwrap()[0].last_used, Some(T0 + 1));

    let disabled = |on| Patch {
        disabled: Some(on),
        ..Patch::default()
    };
    accounts.update(bob.id, disabled(true)).unwrap();
    assert!(accounts.present(b"one").unwrap().is_none());
    accounts.update(bob.id, disabled(false)).unwrap();
    assert!(!accounts.remove_passkey(ann.id, phone.id).unwrap());
    assert!(accounts.remove_passkey(bob.id, phone.id).unwrap());
    assert!(accounts.present(b"one").unwrap().is_none());
    accounts.delete(bob.id).unwrap();
    assert_eq!(rows(&accounts, "SELECT COUNT(*) FROM passkey"), 0);

    for i in 0..MAX_PASSKEYS {
        accounts
            .add_passkey(ann.id, "Key", site, &i.to_be_bytes(), "{}", T0)
            .unwrap();
    }
    let full = accounts.add_passkey(ann.id, "Key", site, b"more", "{}", T0);
    assert!(matches!(full, Err(Error::Conflict(_))));
}

#[test]
fn resetting_takes_every_second_factor_away() {
    let (_dir, accounts) = open();
    let ann = add(&accounts, "ann", Role::Admin);
    let bob = add(&accounts, "bob", Role::Member);
    let fill = |user: i64| {
        with_totp(&accounts, user);
        accounts
            .add_passkey(user, "Key", "x.example.com", &user.to_be_bytes(), "{}", T0)
            .unwrap();
    };
    fill(ann.id);
    fill(bob.id);
    let token = sign_in(&accounts, &bob);
    accounts.reset_factors(bob.id).unwrap();
    assert_eq!(accounts.factors(bob.id).unwrap(), Factors::default());
    assert!(accounts.resolve(&token, T0).unwrap().is_none());
    assert!(accounts.login("bob", PASSWORD, "", T0).unwrap().is_some());
    assert!(accounts.login("ann", PASSWORD, "", T0).unwrap().is_none());
    accounts.reset("ann", PASSWORD, false).unwrap();
    assert_eq!(accounts.factors(ann.id).unwrap(), Factors::default());
    assert!(accounts.login("ann", PASSWORD, "", T0).unwrap().is_some());
    assert!(matches!(accounts.reset_factors(99), Err(Error::Missing)));
}

#[test]
fn a_version_nine_database_gains_second_factors_without_losing_anything() {
    let dir = tempfile::tempdir().unwrap();
    let token = {
        let accounts = Accounts::open(dir.path()).unwrap();
        let ann = add(&accounts, "ann", Role::Admin);
        let conn = accounts.conn();
        conn.execute_batch(BACK_TO_9).unwrap();
        conn.execute_batch("PRAGMA user_version = 9;").unwrap();
        drop(conn);
        sign_in(&accounts, &ann)
    };
    let accounts = Accounts::open(dir.path()).unwrap();
    assert_eq!(rows(&accounts, "PRAGMA user_version"), SCHEMA_VERSION);
    let user = accounts.resolve(&token, T0).unwrap().unwrap().user;
    assert_eq!(accounts.factors(user.id).unwrap(), Factors::default());
    with_totp(&accounts, user.id);
    assert!(dir.path().join("accounts.db.backup-v9").is_file());
}
