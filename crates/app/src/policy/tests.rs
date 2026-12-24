use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Map, Value, json};
use tempfile::TempDir;

use super::*;

fn fixture() -> (TempDir, Policy) {
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("media");
    std::fs::create_dir_all(media.join("audiobooks").join("Author")).unwrap();
    std::fs::create_dir_all(dir.path().join("outside")).unwrap();
    let policy = Policy::new(&Hosted {
        library: dir.path().join("library"),
        media_roots: vec![media],
        uploads: dir.path().join("uploads"),
    })
    .unwrap();
    (dir, policy)
}

fn real(path: &Path) -> String {
    text(&std::fs::canonicalize(path).unwrap()).unwrap()
}

fn root_arg(policy: &Policy, path: &Path) -> R<Value> {
    let mut args = json!({"path": path, "inLibrary": false})
        .as_object()
        .unwrap()
        .clone();
    policy.admit(&Caller::local(), "audio_add_root", &mut args)?;
    Ok(args.remove("path").unwrap())
}

fn stage(policy: &Policy, name: &str, files: &[&str]) -> String {
    let (token, path) = policy.upload(name).unwrap();
    for file in files {
        std::fs::write(path.with_file_name(file), b"data").unwrap();
    }
    token
}

fn admit_as(
    caller: &Caller,
    policy: &Policy,
    op: &str,
    args: Value,
) -> R<(Map<String, Value>, Staged)> {
    let mut args = args.as_object().unwrap().clone();
    let staged = policy.admit(caller, op, &mut args)?;
    Ok((args, staged))
}

fn admit(policy: &Policy, op: &str, args: Value) -> R<(Map<String, Value>, Staged)> {
    admit_as(&Caller::local(), policy, op, args)
}

fn member() -> Caller {
    Caller {
        user: 7,
        role: Role::Member,
    }
}

const ADMIN_ONLY: &[&str] = &[
    "discover_add",
    "set_saved_searches",
    "update_book",
    "bulk_update",
    "set_cover_from_file",
    "set_cover_from_url",
    "remove_cover",
    "embed_metadata",
    "identify",
    "best_metadata",
    "add_books",
    "add_format",
    "remove_format",
    "converter_status",
    "pdf_to_epub",
    "review_spots",
    "review",
    "save_review",
    "claude_ready",
    "claude_set_key",
    "ask_claude",
    "delete_books",
    "audio_add_root",
    "audio_update_root",
    "audio_locate_root",
    "audio_remove_root",
    "audio_forget_missing",
    "audio_issue_copies",
    "audio_issue_pick",
    "audio_issue_ignore",
    "audio_issue_delete",
    "audio_link",
    "audio_unlink",
    "audio_reset_link",
    "audio_transfer_plan",
    "audio_scan",
    "audio_transfer",
    "audible_set_download_target",
    "browse_dirs",
];

#[test]
fn folders_must_resolve_inside_a_media_root_or_the_library() {
    let (dir, policy) = fixture();
    let media = dir.path().join("media");
    let books = media.join("audiobooks");
    std::fs::create_dir_all(dir.path().join("media2")).unwrap();
    std::fs::write(books.join("file.m4b"), b"x").unwrap();

    assert_eq!(root_arg(&policy, &books), Ok(json!(real(&books))));
    assert_eq!(
        root_arg(&policy, &books.join("Author").join("..")),
        Ok(json!(real(&books)))
    );
    assert_eq!(
        root_arg(&policy, &dir.path().join("library")),
        Ok(json!(real(&dir.path().join("library"))))
    );
    let refused = [
        books.join("..").join("..").join("outside"),
        dir.path().join("outside"),
        dir.path().join("media2"),
        dir.path().to_path_buf(),
        Path::new("/").to_path_buf(),
        media.join("missing"),
        books.join("file.m4b"),
        Path::new("media").join("audiobooks"),
    ];
    for path in refused {
        assert_eq!(
            root_arg(&policy, &path),
            Err(format!(
                "Not a folder this server may use: {}",
                path.display()
            ))
        );
    }
    assert_eq!(
        root_arg(&policy, Path::new("")),
        Ok(json!("")),
        "an empty folder is left for the op to reject"
    );
}

#[test]
fn every_op_that_takes_a_folder_is_checked() {
    let (dir, policy) = fixture();
    let books = dir.path().join("media").join("audiobooks");
    let outside = dir.path().join("outside");
    for (op, args) in [
        (
            "audio_update_root",
            json!({"id": 1, "patch": {"path": outside}}),
        ),
        (
            "audio_transfer_plan",
            json!({"ids": [1], "destRootId": null, "destFolder": outside}),
        ),
        (
            "audio_transfer",
            json!({"ids": [1], "destFolder": outside, "mode": "copy", "verify": "quick"}),
        ),
    ] {
        assert!(
            admit(&policy, op, args).is_err(),
            "{op} let {outside:?} through"
        );
    }
    let (args, _) = admit(
        &policy,
        "audio_update_root",
        json!({"id": 1, "patch": {"path": books, "enabled": true}}),
    )
    .unwrap();
    assert_eq!(args["patch"]["path"], json!(real(&books)));
    let (args, _) = admit(
        &policy,
        "audio_transfer",
        json!({"ids": [1], "destRootId": 2, "destFolder": null}),
    )
    .unwrap();
    assert_eq!(args["destFolder"], Value::Null);
}

#[cfg(unix)]
#[test]
fn links_that_leave_the_media_roots_are_refused_and_not_listed() {
    let (dir, policy) = fixture();
    let media = dir.path().join("media");
    std::os::unix::fs::symlink(dir.path().join("outside"), media.join("escape")).unwrap();
    std::os::unix::fs::symlink(media.join("audiobooks"), media.join("alias")).unwrap();

    assert!(root_arg(&policy, &media.join("escape")).is_err());
    assert!(root_arg(&policy, &media.join("escape").join("..")).is_err());
    assert_eq!(
        root_arg(&policy, &media.join("alias")),
        Ok(json!(real(&media.join("audiobooks"))))
    );
    let names: Vec<String> = policy
        .browse(Some(text(&media).unwrap()))
        .unwrap()
        .dirs
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, vec!["alias", "audiobooks"]);
}

#[cfg(unix)]
#[test]
fn a_media_root_that_is_a_link_is_resolved_once_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("disk").join("audiobooks");
    std::fs::create_dir_all(target.join("Author")).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("mounted")).unwrap();
    let policy = Policy::new(&Hosted {
        library: dir.path().join("library"),
        media_roots: vec![dir.path().join("mounted")],
        uploads: dir.path().join("uploads"),
    })
    .unwrap();

    let via_link = dir.path().join("mounted").join("Author");
    assert_eq!(
        root_arg(&policy, &via_link),
        Ok(json!(real(&target.join("Author"))))
    );
    assert!(root_arg(&policy, &target.join("Author")).is_ok());
    assert!(root_arg(&policy, &dir.path().join("disk")).is_err());
    let top = policy.browse(None).unwrap();
    assert_eq!(top.dirs[0].path, real(&target));
}

#[test]
fn a_missing_media_root_stops_the_server_from_starting() {
    let dir = tempfile::tempdir().unwrap();
    let err = Policy::new(&Hosted {
        library: dir.path().join("library"),
        media_roots: vec![dir.path().join("missing")],
        uploads: dir.path().join("uploads"),
    })
    .err()
    .unwrap();
    assert!(err.starts_with(&dir.path().join("missing").display().to_string()));
}

#[test]
fn only_tokens_this_server_issued_resolve_to_uploaded_files() {
    let (dir, policy) = fixture();
    let token = stage(&policy, "Dune.epub", &["Dune.epub"]);
    let staged_dir = dir.path().join("uploads").join(&token);
    let file = staged_dir.join("Dune.epub");

    let (args, staged) = admit(&policy, "add_books", json!({"paths": [token]})).unwrap();
    assert_eq!(args["paths"], json!([real(&file)]));
    assert!(file.exists());
    drop(staged);
    assert!(!staged_dir.exists(), "a consumed upload is removed");
    assert!(admit(&policy, "add_books", json!({"paths": [token]})).is_err());

    let two = stage(&policy, "a.epub", &["a.epub", "b.epub"]);
    let empty = stage(&policy, "c.epub", &[]);
    let kept = stage(&policy, "d.epub", &["d.epub"]);
    let kept_file = dir.path().join("uploads").join(&kept).join("d.epub");
    let forged = [
        "0123456789abcdef0123456789abcdef".to_string(),
        kept.to_uppercase(),
        format!("{kept}/d.epub"),
        format!("../uploads/{kept}"),
        text(&kept_file).unwrap(),
        "/etc/passwd".to_string(),
        two,
        empty,
        String::new(),
    ];
    for token in forged {
        for op in ["add_format", "set_cover_from_file", "audible_connect"] {
            assert_eq!(
                admit(&policy, op, json!({"id": 1, "path": token})).err(),
                Some(format!("Not a file uploaded to this server: {token}")),
                "{op} accepted {token}"
            );
        }
        assert!(admit(&policy, "add_books", json!({"paths": [kept, token]})).is_err());
    }
    assert!(kept_file.exists(), "refused ops consume nothing");

    let (args, _) = admit(&policy, "audible_connect", json!({"path": null})).unwrap();
    assert_eq!(args["path"], Value::Null);
    let (args, staged) = admit(&policy, "add_format", json!({"id": 1, "path": kept})).unwrap();
    assert_eq!(args["path"], json!(real(&kept_file)));
    drop(staged);
    assert!(!kept_file.exists());
}

#[test]
fn uploaded_names_are_reduced_to_a_safe_basename() {
    assert_eq!(basename("Dune.epub"), Ok("Dune.epub".into()));
    assert_eq!(basename("../../etc/passwd"), Ok("passwd".into()));
    assert_eq!(basename("C:\\Users\\me\\Dune.epub"), Ok("Dune.epub".into()));
    assert_eq!(basename("  a\u{0}b\nc.pdf "), Ok("abc.pdf".into()));
    for bad in ["", "dir/", "..", "a/..", ".", "\u{7}"] {
        assert!(basename(bad).is_err(), "{bad:?} accepted");
    }
    let long = format!("{}.epub", "x".repeat(500));
    let short = basename(&long).unwrap();
    assert_eq!(short.len(), NAME_LIMIT);
    assert!(short.ends_with("x.epub"));
    let wide = format!("{}.epub", "é".repeat(300));
    assert!(basename(&wide).unwrap().len() <= NAME_LIMIT);
}

#[test]
fn desktop_only_ops_are_refused() {
    let (_dir, policy) = fixture();
    for op in REFUSED {
        assert_eq!(
            admit(&policy, op, json!({"path": "/"})).err(),
            Some(format!(
                "Command {op} is not available on a Shelfmark server"
            ))
        );
    }
    assert!(admit(&policy, "list_books", json!({})).is_ok());
}

#[test]
fn a_member_may_only_call_the_allowlisted_ops() {
    let (_dir, policy) = fixture();
    for op in ADMIN_ONLY {
        assert_eq!(
            admit_as(&member(), &policy, op, json!({})).err(),
            Some("This needs an admin account".to_string()),
            "{op}"
        );
        assert!(
            admit(&policy, op, json!({})).is_ok(),
            "{op} is refused to an admin"
        );
    }
    for op in MEMBER_OPS {
        assert!(
            admit_as(&member(), &policy, op, json!({})).is_ok(),
            "{op} is refused to a member"
        );
    }
    assert_eq!(
        admit_as(&member(), &policy, "no_such_op", json!({})).err(),
        Some("This needs an admin account".to_string())
    );
}

#[test]
fn desktop_only_ops_are_refused_to_members_and_admins_alike() {
    let (_dir, policy) = fixture();
    for op in REFUSED {
        for caller in [member(), Caller::local()] {
            assert_eq!(
                admit_as(&caller, &policy, op, json!({})).err(),
                Some(format!(
                    "Command {op} is not available on a Shelfmark server"
                ))
            );
        }
    }
}

#[test]
fn a_member_can_still_hand_in_an_uploaded_audible_sign_in() {
    let (_dir, policy) = fixture();
    let token = stage(&policy, "AccountsSettings.json", &["AccountsSettings.json"]);
    let (args, staged) = admit_as(
        &member(),
        &policy,
        "audible_connect",
        json!({"path": token}),
    )
    .unwrap();
    assert_eq!(
        Path::new(args["path"].as_str().unwrap())
            .file_name()
            .unwrap(),
        "AccountsSettings.json"
    );
    assert_eq!(staged.0.len(), 1);
    assert!(
        admit_as(
            &member(),
            &policy,
            "audible_connect",
            json!({"path": "/etc/passwd"})
        )
        .is_err()
    );
}

fn served_ops(source: &str) -> BTreeSet<&str> {
    let mut served = BTreeSet::new();
    let mut pending = Vec::new();
    for line in source.lines() {
        let mut rest = line.trim_start().trim_start_matches('|').trim_start();
        if !rest.starts_with('"') {
            pending.clear();
            continue;
        }
        while let Some(body) = rest.strip_prefix('"') {
            let Some((op, tail)) = body.split_once('"') else {
                break;
            };
            pending.push(op);
            rest = tail.trim_start();
            match rest.strip_prefix('|') {
                Some(next) => rest = next.trim_start(),
                None => break,
            }
        }
        if rest.starts_with("=>") {
            served.extend(pending.drain(..));
        } else if !rest.is_empty() {
            pending.clear();
        }
    }
    served
}

#[test]
fn served_ops_reads_single_multiple_and_wrapped_arms() {
    let source = "\
            \"one\" => out(a),
            \"two\" | \"three\" => out(b),
            \"four\"
                | \"five\" => out(c),
            | \"six\" => out(d),
            \"seven\",
            \"eight\" => out(e),
            let x = \"nine\";
            \"ten\" => {
        ";
    let served: Vec<_> = served_ops(source).into_iter().collect();
    assert_eq!(
        served,
        ["eight", "five", "four", "one", "six", "ten", "three", "two"]
    );
}

#[test]
fn every_op_the_service_serves_is_classified_for_members() {
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("service.rs"),
    )
    .unwrap();
    let served = served_ops(&source);
    assert!(served.len() > 60, "found only {served:?}");
    let member: BTreeSet<&str> = MEMBER_OPS.iter().copied().collect();
    let admin: BTreeSet<&str> = ADMIN_ONLY.iter().copied().collect();
    let refused: BTreeSet<&str> = REFUSED.iter().copied().collect();
    assert_eq!(member.len(), MEMBER_OPS.len(), "an op is listed twice");
    assert!(
        member.is_disjoint(&admin) && member.is_disjoint(&refused) && admin.is_disjoint(&refused)
    );
    let classified: BTreeSet<&str> = member
        .iter()
        .chain(&admin)
        .chain(&refused)
        .copied()
        .collect();
    let unclassified: Vec<_> = served.difference(&classified).collect();
    assert!(unclassified.is_empty(), "not classified: {unclassified:?}");
    let unknown: Vec<_> = classified.difference(&served).collect();
    assert!(unknown.is_empty(), "classified but not served: {unknown:?}");
}

#[test]
fn stale_uploads_are_swept_at_startup() {
    let (dir, policy) = fixture();
    let token = stage(&policy, "a.epub", &["a.epub"]);
    std::fs::create_dir_all(dir.path().join("uploads").join("keep")).unwrap();
    let hosted = Hosted {
        library: dir.path().join("library"),
        media_roots: vec![dir.path().join("media")],
        uploads: dir.path().join("uploads"),
    };
    let restarted = Policy::new(&hosted).unwrap();
    assert!(!dir.path().join("uploads").join(&token).exists());
    assert!(dir.path().join("uploads").join("keep").exists());
    assert!(restarted.uploaded(&token).is_err());
}

#[test]
fn browsing_lists_folders_inside_the_roots_only() {
    let (dir, policy) = fixture();
    let media = dir.path().join("media");
    let books = media.join("audiobooks");
    std::fs::create_dir_all(books.join(".hidden")).unwrap();
    std::fs::create_dir_all(books.join("b-second")).unwrap();
    std::fs::write(books.join("file.m4b"), b"x").unwrap();

    assert_eq!(
        policy.browse(None).unwrap(),
        Listing {
            path: String::new(),
            parent: None,
            dirs: vec![Folder {
                name: real(&media),
                path: real(&media),
            }],
        }
    );
    assert_eq!(policy.browse(Some(" ".into())).unwrap().parent, None);
    let root = policy.browse(Some(text(&media).unwrap())).unwrap();
    assert_eq!(root.path, real(&media));
    assert_eq!(root.parent, Some(String::new()));
    assert_eq!(
        root.dirs,
        vec![Folder {
            name: "audiobooks".into(),
            path: real(&books),
        }]
    );
    let inner = policy.browse(Some(text(&books).unwrap())).unwrap();
    assert_eq!(inner.parent, Some(real(&media)));
    let names: Vec<&str> = inner.dirs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, vec!["Author", "b-second"]);
    for path in [dir.path().join("outside"), books.join("..").join("..")] {
        assert_eq!(
            policy.browse(Some(text(&path).unwrap())),
            Err(format!(
                "Not a folder this server may use: {}",
                path.display()
            ))
        );
    }
}
