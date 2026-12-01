//! The setup token and the sessions it unlocks. One [`Access`] serves the
//! whole first-run setup, so the browser that entered the token in the
//! database step (before any database exists) stays unlocked in the setup
//! that follows it.

use std::{
    collections::HashMap,
    fmt, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::{StatusCode, request::Parts},
};
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use serde::Deserialize;
use subtle::ConstantTimeEq;
use tracing::{info, warn};
use url::Url;

use super::{TOKEN_FILE_NAME, config_dir, random_secret, remove_token_file};

pub(super) const SESSION_COOKIE: &str = "setup_session";
/// How long a setup cookie unlocks the setup API.
const SESSION_LIFETIME: Duration = Duration::from_secs(30 * 60);
const TOKEN_HEADER: &str = "x-setup-token";

/// The token, the sessions it opened and where the token file goes.
pub struct Access {
    token: String,
    /// The token comes from `SETUP_TOKEN`: it is never logged or written.
    fixed: bool,
    base_url: Option<Url>,
    token_file: PathBuf,
    sessions: Mutex<HashMap<String, Instant>>,
}

// No derive: the token must never be printed.
impl fmt::Debug for Access {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Access").finish_non_exhaustive()
    }
}

impl Access {
    /// A new token. `base_url` is the configured one, if any; the token file
    /// goes next to `config_path`.
    #[must_use]
    pub fn new(base_url: Option<Url>, config_path: &Path) -> Arc<Self> {
        Self::with_fixed_token(base_url, config_path, None)
    }

    /// Like [`Access::new`], but `fixed` (the `SETUP_TOKEN` setting) is the
    /// token if it isn't blank. A fixed token is never logged and never
    /// written to the token file, which only says where the token comes from.
    #[must_use]
    pub fn with_fixed_token(
        base_url: Option<Url>,
        config_path: &Path,
        fixed: Option<String>,
    ) -> Arc<Self> {
        let fixed = fixed.filter(|t| !t.trim().is_empty());
        Arc::new(Self {
            fixed: fixed.is_some(),
            token: fixed.unwrap_or_else(random_secret),
            base_url,
            token_file: config_dir(Some(config_path)).join(TOKEN_FILE_NAME),
            sessions: Mutex::new(HashMap::new()),
        })
    }

    #[must_use]
    pub fn token(&self) -> &str {
        &self.token
    }

    #[must_use]
    pub fn token_file(&self) -> &Path {
        &self.token_file
    }

    /// What the file and the log show: the clickable setup URL if a base_url
    /// is configured, otherwise only the bare token. For a fixed token only
    /// a note on where it comes from, never the token.
    #[must_use]
    pub fn token_line(&self) -> String {
        if self.fixed {
            return "The setup token is the value of SETUP_TOKEN.".to_string();
        }
        match &self.base_url {
            Some(base) => format!(
                "{}/setup?token={}",
                base.as_str().trim_end_matches('/'),
                self.token
            ),
            None => self.token.clone(),
        }
    }

    /// Writes the token file (mode 0600), replacing an older one.
    ///
    /// # Errors
    /// If the file can't be written, e.g. the directory doesn't exist or isn't writable.
    pub fn write_token_file(&self) -> io::Result<()> {
        use std::io::Write;
        match std::fs::remove_file(&self.token_file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&self.token_file)?;
        writeln!(file, "{}", self.token_line())
    }

    /// Logs the token and writes the token file; if that fails, the token is
    /// only in the log.
    pub fn announce(&self) {
        if self.fixed {
            // Only the note, in the log and in the file.
            if let Err(e) = self.write_token_file() {
                warn!(
                    "Couldn't write the setup token file {}: {e}",
                    self.token_file.display()
                );
            }
            info!("{}", self.token_line());
            return;
        }
        match self.write_token_file() {
            Ok(()) => info!(
                "Setup token: {} (also in {})",
                self.token_line(),
                self.token_file.display()
            ),
            Err(e) => {
                warn!(
                    "Couldn't write the setup token file {}: {e}",
                    self.token_file.display()
                );
                info!("Setup token: {}", self.token_line());
            }
        }
    }

    /// Whether `input` (the bare token or a URL with `token=`) is the token.
    #[must_use]
    pub fn token_matches(&self, input: &str) -> bool {
        super::extract_token(input)
            .as_bytes()
            .ct_eq(self.token.as_bytes())
            .into()
    }

    /// Starts a session for a valid token; its id is what the cookie holds.
    fn open_session(&self, input: &str) -> Option<String> {
        if !self.token_matches(input) {
            return None;
        }
        let id = random_secret();
        let now = Instant::now();
        let mut sessions = self.sessions.lock().unwrap();
        sessions.retain(|_, expires| *expires > now);
        sessions.insert(id.clone(), now + SESSION_LIFETIME);
        Some(id)
    }

    fn session_valid(&self, id: &str) -> bool {
        self.sessions
            .lock()
            .unwrap()
            .get(id)
            .is_some_and(|expires| *expires > Instant::now())
    }

    pub(super) fn secure_cookie(&self) -> bool {
        self.base_url
            .as_ref()
            .is_some_and(|u| u.scheme() == "https")
    }

    /// Ends the setup: the token file is deleted and every session ends.
    pub(super) fn finish(&self) {
        if let Err(e) = remove_token_file(&self.token_file) {
            warn!(
                "Couldn't delete the setup token file {}: {e}",
                self.token_file.display()
            );
        }
        self.sessions.lock().unwrap().clear();
    }
}

/// A state that holds an [`Access`]: what [`SetupAuth`] and the token
/// exchange need, so the database step and the setup proper share them.
pub trait HasAccess {
    fn access(&self) -> &Access;
}

impl<T: HasAccess> HasAccess for Arc<T> {
    fn access(&self) -> &Access {
        (**self).access()
    }
}

/// Proof that a request is unlocked by the setup token: the setup cookie, or
/// the token itself in the `x-setup-token` header. Every setup API call
/// beyond the token exchange takes it.
#[derive(Debug)]
pub struct SetupAuth;

impl<S: HasAccess + Send + Sync> FromRequestParts<S> for SetupAuth {
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let access = state.access();
        let by_header = parts
            .headers
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| access.token_matches(v));
        let jar = CookieJar::from_headers(&parts.headers);
        let by_cookie = jar
            .get(SESSION_COOKIE)
            .is_some_and(|c| access.session_valid(c.value()));
        if by_header || by_cookie {
            Ok(Self)
        } else {
            Err(StatusCode::UNAUTHORIZED)
        }
    }
}

#[derive(Deserialize)]
pub(super) struct TokenBody {
    token: String,
}

/// Exchanges the token for the setup cookie. The token stays valid, so a
/// reload or another tab can exchange it again.
pub(super) async fn exchange_token<S: HasAccess>(
    State(state): State<S>,
    jar: CookieJar,
    Json(body): Json<TokenBody>,
) -> Result<(CookieJar, StatusCode), StatusCode> {
    let access = state.access();
    let id = access
        .open_session(&body.token)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let cookie = Cookie::build((SESSION_COOKIE, id))
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(access.secure_cookie())
        .path("/api/setup")
        .max_age(time::Duration::seconds(SESSION_LIFETIME.as_secs() as i64))
        .build();
    Ok((jar.add(cookie), StatusCode::NO_CONTENT))
}

/// 204 if the request is unlocked, otherwise 401.
pub(super) async fn session(_auth: SetupAuth) -> StatusCode {
    StatusCode::NO_CONTENT
}
