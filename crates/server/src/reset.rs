use std::io::{BufRead, IsTerminal, Read};
use std::path::Path;

use shelfmark_accounts::{Accounts, MAX_PASSWORD};

const USAGE: &str = "usage: shelfmark-server reset-password <name> [--create]
  reads the new password from standard input (one line, at least 12 characters)
  SHELFMARK_DATA_DIR must name the data directory of the server";

pub fn run(args: &[String]) -> Result<(), String> {
    let data = std::env::var("SHELFMARK_DATA_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .ok_or("SHELFMARK_DATA_DIR is not set")?;
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        eprintln!("Type the new password (it is shown as you type) and press Enter:");
    }
    let done = reset(Path::new(&data), args, &mut stdin.lock())?;
    println!("shelfmark-server: {done}");
    Ok(())
}

pub fn reset(data: &Path, args: &[String], input: &mut impl BufRead) -> Result<String, String> {
    let mut name = None;
    let mut create = false;
    for arg in args {
        match arg.as_str() {
            "--create" => create = true,
            flag if flag.starts_with("--") => {
                return Err(format!("unknown option {flag}\n{USAGE}"));
            }
            other => {
                if name.replace(other).is_some() {
                    return Err(format!("give one name\n{USAGE}"));
                }
            }
        }
    }
    let name = name.ok_or(format!("give the name of the user\n{USAGE}"))?;
    if !create && !data.join("accounts.db").is_file() {
        return Err(format!(
            "{} has no accounts yet; add --create to make {name} the first admin",
            data.display()
        ));
    }
    let mut line = String::new();
    input
        .take(MAX_PASSWORD as u64 * 4 + 2)
        .read_line(&mut line)
        .map_err(|err| format!("could not read the password: {err}"))?;
    let password = line.trim_end_matches(['\r', '\n']);
    if password.is_empty() {
        return Err("no password was given on standard input".into());
    }
    let accounts = Accounts::open(data)
        .map_err(|err| format!("{}: {err}", data.join("accounts.db").display()))?;
    let before = accounts.count().map_err(|err| err.to_string())?;
    let user = accounts
        .reset(name, password, create)
        .map_err(|err| match err {
            shelfmark_accounts::Error::Missing => {
                format!("there is no user named {name}; add --create to make one")
            }
            err => err.to_string(),
        })?;
    let after = accounts.count().map_err(|err| err.to_string())?;
    if after > before {
        Ok(format!("created the admin {}", user.name))
    } else {
        Ok(format!(
            "changed the password of {}, turned the account on, made it an admin, removed its two-factor authentication and passkeys and signed it out everywhere",
            user.name
        ))
    }
}
