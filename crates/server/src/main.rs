mod auth;
mod routes;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use shelfmark_app::jobs::JobEvent;
use shelfmark_app::{Hosted, Service};

use crate::auth::{Gate, Sessions};
use crate::routes::Server;

const DEFAULT_BIND: &str = "0.0.0.0:8080";
const DEFAULT_MAX_UPLOAD_MB: u64 = 1024;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(8);

struct Config {
    library: PathBuf,
    data: PathBuf,
    media_roots: Vec<PathBuf>,
    bind: String,
    static_dir: PathBuf,
    password: Option<String>,
    max_upload: u64,
}

fn config(var: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
    let var = |name: &str| var(name).filter(|v| !v.is_empty());
    let required = |name: &str| {
        var(name)
            .map(PathBuf::from)
            .ok_or(format!("{name} is not set"))
    };
    let password = match (var("SHELFMARK_PASSWORD"), var("SHELFMARK_PASSWORD_FILE")) {
        (Some(_), Some(_)) => {
            return Err("set SHELFMARK_PASSWORD or SHELFMARK_PASSWORD_FILE, not both".into());
        }
        (Some(password), None) => Some(password),
        (None, Some(file)) => Some(
            std::fs::read_to_string(&file)
                .map_err(|err| format!("SHELFMARK_PASSWORD_FILE {file}: {err}"))?
                .trim_end_matches(['\r', '\n'])
                .to_string(),
        ),
        (None, None) => None,
    };
    let password = match var("SHELFMARK_AUTH").as_deref() {
        Some("proxy") => None,
        None | Some("password") => match password.filter(|p| !p.is_empty()) {
            Some(password) => Some(password),
            None => {
                return Err("set SHELFMARK_PASSWORD or SHELFMARK_PASSWORD_FILE, or SHELFMARK_AUTH=proxy behind a proxy that signs users in".into());
            }
        },
        Some(other) => {
            return Err(format!(
                "SHELFMARK_AUTH must be proxy or password, not {other}"
            ));
        }
    };
    let max_upload = match var("SHELFMARK_MAX_UPLOAD_MB") {
        Some(mb) => mb
            .parse::<u64>()
            .map_err(|_| format!("SHELFMARK_MAX_UPLOAD_MB is not a number: {mb}"))?,
        None => DEFAULT_MAX_UPLOAD_MB,
    };
    Ok(Config {
        library: required("SHELFMARK_LIBRARY")?,
        data: required("SHELFMARK_DATA_DIR")?,
        media_roots: var("SHELFMARK_MEDIA_ROOTS")
            .map(|roots| {
                std::env::split_paths(&roots)
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        bind: var("SHELFMARK_BIND").unwrap_or_else(|| DEFAULT_BIND.into()),
        static_dir: var("SHELFMARK_STATIC_DIR")
            .map_or_else(|| PathBuf::from("build"), PathBuf::from),
        password,
        max_upload: max_upload.saturating_mul(1 << 20),
    })
}

async fn shutdown() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = interrupt => {}
        _ = terminate => {}
    }
}

fn running(service: &Service) -> Vec<u64> {
    service
        .jobs()
        .into_iter()
        .filter(|job| matches!(job.event, None | Some(JobEvent::Progress { .. })))
        .map(|job| job.id)
        .collect()
}

async fn run() -> Result<(), String> {
    let config = config(|name| std::env::var(name).ok())?;
    std::fs::create_dir_all(&config.data)
        .map_err(|err| format!("SHELFMARK_DATA_DIR {}: {err}", config.data.display()))?;
    let gate = match &config.password {
        Some(password) => Gate::Password(Box::new(Sessions::new(
            &auth::secret(&config.data.join("session.key"))?,
            password,
        ))),
        None => Gate::Proxy,
    };
    let hosted = Hosted {
        library: config.library.clone(),
        media_roots: config.media_roots.clone(),
        uploads: config.data.join("uploads"),
    };
    let data = config.data.clone();
    let service = tokio::task::spawn_blocking(move || {
        Service::hosted(&data.join("config"), &data.join("cache"), hosted)
    })
    .await
    .map_err(|err| err.to_string())??;
    let server = Server::new(service.clone(), gate, &config.static_dir, config.max_upload);
    let listener = tokio::net::TcpListener::bind(&config.bind)
        .await
        .map_err(|err| format!("SHELFMARK_BIND {}: {err}", config.bind))?;
    println!(
        "shelfmark-server {} serving {} on http://{}",
        env!("CARGO_PKG_VERSION"),
        config.library.display(),
        listener.local_addr().map_err(|err| err.to_string())?
    );
    axum::serve(listener, routes::router(server))
        .with_graceful_shutdown(shutdown())
        .await
        .map_err(|err| err.to_string())?;
    for id in running(&service) {
        let _ = service
            .call("job_cancel", serde_json::json!({ "id": id }))
            .await;
    }
    let deadline = Instant::now() + SHUTDOWN_GRACE;
    while !running(&service).is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!("shelfmark-server stopped");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("shelfmark-server: {err}");
            ExitCode::FAILURE
        }
    }
}
