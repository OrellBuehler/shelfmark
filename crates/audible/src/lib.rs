mod client;
mod download;
mod identity;
mod license;
mod login;
mod product;
mod sign;
#[cfg(test)]
mod testserver;

pub use client::{RemoteBook, fetch_cover, fetch_library, parse_library};
pub use download::{cancellable, download};
pub use identity::{
    Account, MAX_ACCOUNTS_FILE, default_libation_path, load_libation, parse_libation,
    read_libation, remove_account, set_email,
};
pub use license::{Chapter, Drm, License, Quality, parse_license, request_license};
pub use login::{
    Pending, Registration, fetch_email, merge_accounts, parse_registration, register, register_at,
};
pub use product::{Product, fetch_product, parse_product};
pub use sign::{Signer, signature_headers};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not read the Libation accounts file: {0}")]
    Json(#[from] serde_json::Error),
    #[error("network error: {0}")]
    Http(reqwest::Error),
    #[error("{0}")]
    Account(String),
    #[error("Audible answered with status {status}: {message}")]
    Api { status: u16, message: String },
    #[error("{0}")]
    Denied(String),
    #[error("{0}")]
    Throttled(String),
    #[error("{0}")]
    Unavailable(String),
    #[error("Audible sent an answer Shelfmark could not use: {0}")]
    BadResponse(String),
    #[error(
        "Audible's download link has expired or was refused. Request the download again to get a new link."
    )]
    LinkExpired,
    #[error(
        "The download stopped before the whole file arrived. Start it again to continue where it left off."
    )]
    Incomplete,
    #[error("cancelled")]
    Cancelled,
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Error::Http(error.without_url())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
