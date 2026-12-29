mod abs;
mod auth;
mod eink;
mod factors;
mod log;
mod look;
mod mcp;
mod opds;
mod openapi;
mod profiles;
mod reset;
mod routes;
#[cfg(test)]
mod tests;

use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::pin::{Pin, pin};
use std::process::ExitCode;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::ConnectInfo;
use axum::http::{HeaderName, Request};
use hyper::body::Incoming;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use shelfmark_accounts::{Accounts, MIN_PASSWORD, clean, now};
use shelfmark_app::jobs::JobEvent;
use shelfmark_app::{Caller, Hosted, PrefsStore, Security, Service, Smtp};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::Sleep;
use tower::ServiceExt;

use crate::auth::{
    ADMIN_USER, Gate, MIN_PROXY_SECRET, USER_HEADER, adopt_now, blocking, setup_code,
};
use crate::routes::Server;

const DEFAULT_BIND: &str = "0.0.0.0:8080";
const DEFAULT_MAX_UPLOAD_MB: u64 = 1024;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(8);
const PURGE_EVERY: Duration = Duration::from_secs(60 * 60);
const MAIL_EVERY: Duration = Duration::from_secs(5 * 60);
const HEADER_TIMEOUT: Duration = Duration::from_secs(15);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);
const MAX_CONNECTIONS: usize = 512;
#[cfg(unix)]
const FILE_LIMIT: libc::rlim_t = 65536;

struct Config {
    library: PathBuf,
    data: PathBuf,
    media_roots: Vec<PathBuf>,
    bind: String,
    static_dir: PathBuf,
    password: Option<String>,
    admin: Option<String>,
    proxy: bool,
    proxy_secret: Option<String>,
    proxy_header: String,
    secure_cookie: bool,
    max_upload: u64,
    smtp: Option<Smtp>,
}

pub struct Limits {
    pub header: Duration,
    pub stall: Duration,
    pub connections: usize,
}

fn secret(
    var: &impl Fn(&str) -> Option<String>,
    name: &str,
    file: &str,
) -> Result<Option<String>, String> {
    match (var(name), var(file)) {
        (Some(_), Some(_)) => Err(format!("set {name} or {file}, not both")),
        (Some(value), None) => Ok(Some(value)),
        (None, Some(path)) => Ok(Some(
            std::fs::read_to_string(&path)
                .map_err(|err| format!("{file} {path}: {err}"))?
                .trim_end_matches(['\r', '\n'])
                .to_string(),
        )),
        (None, None) => Ok(None),
    }
}

fn smtp(var: &impl Fn(&str) -> Option<String>) -> Result<Option<Smtp>, String> {
    const REST: [&str; 6] = [
        "SHELFMARK_SMTP_PORT",
        "SHELFMARK_SMTP_SECURITY",
        "SHELFMARK_SMTP_USER",
        "SHELFMARK_SMTP_PASSWORD",
        "SHELFMARK_SMTP_PASSWORD_FILE",
        "SHELFMARK_SMTP_FROM",
    ];
    let Some(host) = var("SHELFMARK_SMTP_HOST") else {
        return match REST.into_iter().find(|name| var(name).is_some()) {
            Some(name) => Err(format!("{name} is only used with SHELFMARK_SMTP_HOST")),
            None => Ok(None),
        };
    };
    let security = match var("SHELFMARK_SMTP_SECURITY").as_deref() {
        None | Some("starttls") => Security::StartTls,
        Some("tls") => Security::Tls,
        Some("none") => Security::None,
        Some(other) => {
            return Err(format!(
                "SHELFMARK_SMTP_SECURITY must be starttls, tls or none, not {other}"
            ));
        }
    };
    let port = match var("SHELFMARK_SMTP_PORT") {
        Some(port) => port
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or(format!("SHELFMARK_SMTP_PORT is not a port: {port}"))?,
        None => match security {
            Security::StartTls => 587,
            Security::Tls => 465,
            Security::None => 25,
        },
    };
    let user = var("SHELFMARK_SMTP_USER");
    let password = secret(
        var,
        "SHELFMARK_SMTP_PASSWORD",
        "SHELFMARK_SMTP_PASSWORD_FILE",
    )?;
    if user.is_some() != password.is_some() {
        return Err("set SHELFMARK_SMTP_USER together with SHELFMARK_SMTP_PASSWORD".into());
    }
    let smtp = Smtp {
        host,
        port,
        security,
        user,
        password,
        from: var("SHELFMARK_SMTP_FROM")
            .ok_or("SHELFMARK_SMTP_FROM is not set: the address Kindle mail is sent from")?,
    };
    Ok(Some(smtp))
}

fn config(var: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
    let var = |name: &str| var(name).filter(|v| !v.is_empty());
    let required = |name: &str| {
        var(name)
            .map(PathBuf::from)
            .ok_or(format!("{name} is not set"))
    };
    let password = secret(&var, "SHELFMARK_PASSWORD", "SHELFMARK_PASSWORD_FILE")?;
    let proxy_secret = var("SHELFMARK_PROXY_SECRET");
    let proxy_header = var("SHELFMARK_PROXY_USER_HEADER");
    let admin = var("SHELFMARK_ADMIN_USER");
    if let Some(admin) = &admin {
        clean(admin).map_err(|err| format!("SHELFMARK_ADMIN_USER: {err}"))?;
    }
    let proxy = match var("SHELFMARK_AUTH").as_deref() {
        Some("proxy") => true,
        None | Some("password") => false,
        Some(other) => {
            return Err(format!(
                "SHELFMARK_AUTH must be proxy or password, not {other}"
            ));
        }
    };
    let password = password.filter(|p| !p.is_empty());
    if proxy {
        if password.is_some() {
            return Err("SHELFMARK_AUTH=proxy signs users in by header, so there are no passwords; unset SHELFMARK_PASSWORD and SHELFMARK_PASSWORD_FILE".into());
        }
        if proxy_secret
            .as_ref()
            .is_some_and(|s| s.chars().count() < MIN_PROXY_SECRET)
        {
            return Err(format!(
                "SHELFMARK_PROXY_SECRET must be at least {MIN_PROXY_SECRET} characters long"
            ));
        }
        if let Some(header) = &proxy_header {
            HeaderName::from_bytes(header.as_bytes()).map_err(|_| {
                format!("SHELFMARK_PROXY_USER_HEADER is not a header name: {header}")
            })?;
        }
    } else {
        if proxy_secret.is_some() {
            return Err("SHELFMARK_PROXY_SECRET is only used with SHELFMARK_AUTH=proxy".into());
        }
        if proxy_header.is_some() {
            return Err(
                "SHELFMARK_PROXY_USER_HEADER is only used with SHELFMARK_AUTH=proxy".into(),
            );
        }
        if password
            .as_ref()
            .is_some_and(|p| p.chars().count() < MIN_PASSWORD)
        {
            return Err(format!(
                "the password must be at least {MIN_PASSWORD} characters long"
            ));
        }
    }
    let secure_cookie = match var("SHELFMARK_INSECURE_COOKIE").as_deref() {
        None | Some("0") => true,
        Some("1") => false,
        Some(other) => {
            return Err(format!(
                "SHELFMARK_INSECURE_COOKIE must be 1 or 0, not {other}"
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
        admin,
        proxy,
        proxy_secret,
        proxy_header: proxy_header.unwrap_or_else(|| USER_HEADER.into()),
        secure_cookie,
        max_upload: max_upload.saturating_mul(1 << 20),
        smtp: smtp(&var)?,
    })
}

struct Stalled {
    stream: TcpStream,
    limit: Duration,
    since: Option<Pin<Box<Sleep>>>,
}

impl Stalled {
    fn check<T>(&mut self, cx: &mut Context<'_>, poll: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if poll.is_ready() {
            self.since = None;
            return poll;
        }
        let limit = self.limit;
        let since = self
            .since
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
        match since.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(Err(io::ErrorKind::TimedOut.into())),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl AsyncRead for Stalled {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Stalled {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.stream).poll_write(cx, buf);
        this.check(cx, poll)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.stream).poll_write_vectored(cx, bufs);
        this.check(cx, poll)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.stream).poll_flush(cx);
        this.check(cx, poll)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let poll = Pin::new(&mut this.stream).poll_shutdown(cx);
        this.check(cx, poll)
    }
}

pub async fn serve(
    listener: TcpListener,
    app: Router,
    limits: Limits,
    stop: impl Future<Output = ()>,
) {
    let mut http = hyper::server::conn::http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(limits.header);
    let graceful = GracefulShutdown::new();
    let slots = Arc::new(Semaphore::new(limits.connections));
    let mut stop = pin!(stop);
    loop {
        let permit = tokio::select! {
            permit = slots.clone().acquire_owned() => permit.expect("the semaphore is never closed"),
            () = &mut stop => break,
        };
        let (stream, peer) = tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                Err(err) => {
                    eprintln!("shelfmark-server: could not accept a connection: {err}");
                    tokio::time::sleep(ACCEPT_BACKOFF).await;
                    continue;
                }
            },
            () = &mut stop => break,
        };
        let app = app
            .clone()
            .map_request(move |mut request: Request<Incoming>| {
                request.extensions_mut().insert(ConnectInfo(peer));
                request
            });
        let io = TokioIo::new(Stalled {
            stream,
            limit: limits.stall,
            since: None,
        });
        let conn = graceful.watch(http.serve_connection(io, TowerToHyperService::new(app)));
        tokio::spawn(async move {
            let _ = conn.await;
            drop(permit);
        });
    }
    drop(listener);
    let _ = tokio::time::timeout(SHUTDOWN_GRACE, graceful.shutdown()).await;
}

#[cfg(unix)]
fn connection_limit() -> usize {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return MAX_CONNECTIONS / 4;
    }
    let wanted = limit.rlim_max.min(FILE_LIMIT);
    if limit.rlim_cur < wanted {
        let raised = libc::rlimit {
            rlim_cur: wanted,
            ..limit
        };
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) } == 0 {
            limit = raised;
        }
    }
    (limit.rlim_cur / 4).clamp(16, MAX_CONNECTIONS as libc::rlim_t) as usize
}

#[cfg(not(unix))]
fn connection_limit() -> usize {
    MAX_CONNECTIONS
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
        .jobs(&Caller::local())
        .into_iter()
        .filter(|job| matches!(job.event, None | Some(JobEvent::Progress { .. })))
        .map(|job| job.id)
        .collect()
}

async fn bootstrap(
    accounts: &Arc<Accounts>,
    service: &Service,
    admin: &str,
    password: Option<&str>,
) -> Result<Option<String>, String> {
    let existing = {
        let accounts = accounts.clone();
        blocking(move || accounts.count())
            .await
            .map_err(|err| err.to_string())?
    };
    if existing > 0 {
        if password.is_some() {
            println!("shelfmark-server: accounts exist, so SHELFMARK_PASSWORD is ignored");
        }
        adopt_now(accounts, service).await;
        return Ok(None);
    }
    let Some(password) = password else {
        let code = setup_code()?;
        println!(
            "shelfmark-server: there are no accounts yet. Open the server in a browser and create the first admin with this setup code:\n\n    {code}\n"
        );
        return Ok(Some(code));
    };
    let (created, admin, password) = (accounts.clone(), admin.to_string(), password.to_string());
    let user = blocking(move || created.setup(&admin, &password))
        .await
        .map_err(|err| err.to_string())?;
    println!(
        "shelfmark-server: created the admin {} from SHELFMARK_PASSWORD",
        user.name
    );
    adopt_now(accounts, service).await;
    Ok(None)
}

async fn run() -> Result<(), String> {
    let config = config(|name| std::env::var(name).ok())?;
    std::fs::create_dir_all(&config.data)
        .map_err(|err| format!("SHELFMARK_DATA_DIR {}: {err}", config.data.display()))?;
    let accounts = Arc::new(
        Accounts::open(&config.data)
            .map_err(|err| format!("{}: {err}", config.data.join("accounts.db").display()))?,
    );
    accounts.purge(now()).map_err(|err| err.to_string())?;
    let connections = connection_limit();
    let hosted = Hosted {
        library: config.library.clone(),
        media_roots: config.media_roots.clone(),
        uploads: config.data.join("uploads"),
    };
    let data = config.data.clone();
    let prefs: Arc<dyn PrefsStore> = accounts.clone();
    let service = tokio::task::spawn_blocking(move || {
        Service::hosted(
            &data.join("config"),
            &data.join("cache"),
            hosted,
            Some(prefs),
        )
    })
    .await
    .map_err(|err| err.to_string())??;
    for problem in service.unavailable_locations() {
        eprintln!("shelfmark-server: {problem}");
    }
    let gate = if config.proxy {
        if config.proxy_secret.is_none() {
            eprintln!(
                "shelfmark-server: SHELFMARK_PROXY_SECRET is not set, so anyone who can reach this port directly can sign in as any user by sending the {} header; set a secret that the proxy also sends, or make sure only the proxy can reach this port",
                config.proxy_header
            );
        }
        adopt_now(&accounts, &service).await;
        Gate::proxy(
            accounts.clone(),
            config.proxy_secret.as_deref(),
            &config.proxy_header,
            config.admin.as_deref(),
        )?
    } else {
        let code = bootstrap(
            &accounts,
            &service,
            config.admin.as_deref().unwrap_or(ADMIN_USER),
            config.password.as_deref(),
        )
        .await?;
        Gate::accounts(accounts.clone(), config.secure_cookie, code)?
    };
    let sweeper = accounts.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(PURGE_EVERY).await;
            let accounts = sweeper.clone();
            if let Err(err) = blocking(move || accounts.purge(now())).await {
                eprintln!("shelfmark-server: could not remove expired sessions: {err}");
            }
        }
    });
    if let Some(smtp) = config.smtp.clone() {
        service.set_smtp(smtp)?;
        let mailer = service.clone();
        tokio::spawn(async move {
            loop {
                let service = mailer.clone();
                if let Err(err) = blocking(move || service.kindle_sweep()).await {
                    eprintln!(
                        "shelfmark-server: could not send Kindle mail, will try again: {err}"
                    );
                }
                tokio::select! {
                    () = tokio::time::sleep(MAIL_EVERY) => {}
                    () = mailer.kindle_wake() => {}
                }
            }
        });
    }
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
    serve(
        listener,
        routes::router(server),
        Limits {
            header: HEADER_TIMEOUT,
            stall: STALL_TIMEOUT,
            connections,
        },
        shutdown(),
    )
    .await;
    for id in running(&service) {
        let _ = service
            .call(
                &Caller::local(),
                "job_cancel",
                serde_json::json!({ "id": id }),
            )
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => run().await,
        Some("reset-password") => reset::run(&args[1..]),
        Some("openapi") => {
            print!("{}", openapi::text());
            Ok(())
        }
        Some(other) => Err(format!(
            "unknown command {other}; start the server without arguments or run: shelfmark-server reset-password <name> [--create]"
        )),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("shelfmark-server: {err}");
            ExitCode::FAILURE
        }
    }
}
