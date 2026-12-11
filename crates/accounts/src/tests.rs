use std::sync::Arc;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

const PASSWORD: &str = "correct horse battery";
const T0: i64 = 1_800_000_000_000;
const MINUTE: i64 = 60 * 1000;

fn open() -> (TempDir, Accounts) {
    let dir = tempfile::tempdir().unwrap();
    let accounts = Accounts::open(dir.path()).unwrap();
    (dir, accounts)
}

fn add(accounts: &Accounts, name: &str, role: Role) -> User {
    accounts.create(name, Some(PASSWORD), role).unwrap()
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
    assert!(!accounts.revoke(ann.id, &other.to_uppercase()).unwrap());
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
fn proxy_users_are_created_on_first_sight() {
    let (_dir, accounts) = open();
    let (first, was_first) = accounts.proxy_user("alice", Some("root")).unwrap().unwrap();
    assert!(was_first);
    assert_eq!(
        (first.id, first.role, first.has_password),
        (1, Role::Admin, false)
    );

    let (again, was_first) = accounts
        .proxy_user(" ALICE ", Some("root"))
        .unwrap()
        .unwrap();
    assert!(!was_first);
    assert_eq!(again, first);

    let (bob, was_first) = accounts.proxy_user("bob", Some("root")).unwrap().unwrap();
    assert!(!was_first);
    assert_eq!((bob.id, bob.role), (2, Role::Member));
    let (root, _) = accounts.proxy_user("Root", Some("root")).unwrap().unwrap();
    assert_eq!(root.role, Role::Admin);
    let (cy, _) = accounts.proxy_user("cy", None).unwrap().unwrap();
    assert_eq!(cy.role, Role::Member);

    assert!(accounts.proxy_user("", None).unwrap().is_none());
    assert!(accounts.proxy_user("a\nb", None).unwrap().is_none());
    assert!(
        accounts
            .proxy_user(&"x".repeat(65), None)
            .unwrap()
            .is_none()
    );
    assert_eq!(accounts.count().unwrap(), 4);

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
    assert_eq!(accounts.count().unwrap(), 4);
}

#[test]
fn the_admin_name_does_not_promote_a_user_that_already_exists() {
    let (_dir, accounts) = open();
    add(&accounts, "ann", Role::Admin);
    add(&accounts, "root", Role::Member);
    let (root, was_first) = accounts.proxy_user("root", Some("root")).unwrap().unwrap();
    assert!(!was_first);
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

    let key = "k".repeat(MAX_KEY);
    accounts.set(ann.id, &key, json!(1)).unwrap();
    for refused in ["".to_string(), "k".repeat(MAX_KEY + 1)] {
        assert!(
            accounts.set(ann.id, &refused, json!(1)).is_err(),
            "{refused:?}"
        );
    }
    let wide = "é".repeat(MAX_KEY);
    accounts.set(ann.id, &wide, json!(1)).unwrap();

    let fits = Value::String("v".repeat(MAX_VALUE - 2));
    accounts.set(ann.id, "big", fits.clone()).unwrap();
    assert_eq!(accounts.get(ann.id).unwrap()["big"], fits);
    let large = Value::String("v".repeat(MAX_VALUE - 1));
    let refused = accounts.set(ann.id, "big", large).unwrap_err();
    assert!(refused.contains("64 KiB"), "{refused}");
    assert_eq!(
        accounts.get(ann.id).unwrap()["big"],
        fits,
        "a refused write changes nothing"
    );
    assert!(
        accounts
            .set(ann.id, "big", json!(["é".repeat(MAX_VALUE / 2)]))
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
    assert_eq!(rows(&accounts, "PRAGMA user_version"), 1);
    let mode: String = accounts
        .conn()
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    drop(accounts);

    let conn = Connection::open(dir.path().join("accounts.db")).unwrap();
    conn.pragma_update(None, "user_version", 2).unwrap();
    drop(conn);
    assert!(matches!(
        Accounts::open(dir.path()),
        Err(Error::SchemaVersion(2))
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
