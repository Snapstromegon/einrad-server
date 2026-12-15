//! The setup API's logic (ADR 0011): which steps are missing, the test mail
//! and the completion that writes `config.toml` and creates the admin.
//!
//! Nothing here returns or logs a secret except the one-time metrics token
//! of a completion and the content of a config that couldn't be written (for
//! the user to save by hand).

use crate::ids::UserId;
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tracing::{info, warn};
use url::Url;

use super::{Handover, SetupState};
use crate::{
    admin_user,
    config::{CliArgs, ConfigFile, DEFAULT_CONFIG_PATH, Settings, non_blank},
    federation_representatives,
    mailer::{build_mailer, scrub},
    seed, startup,
    system_settings::{self, SmtpSettings},
    utils::check_password,
};

const TEST_MAIL_TIMEOUT: Duration = Duration::from_secs(20);

/// What a pending setup works on: the database, the CLI/environment values
/// (which are never written) and where the config file goes.
pub struct SetupEnv {
    pub db: SqlitePool,
    pub cli: CliArgs,
    /// `--config`/`CONFIG`, default `./config.toml`.
    pub config_path: PathBuf,
}

impl SetupEnv {
    #[must_use]
    pub fn new(db: SqlitePool, cli: CliArgs) -> Self {
        let config_path = cli
            .config
            .clone()
            .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));
        Self {
            db,
            cli,
            config_path,
        }
    }

    /// The config file as it is on disk now; a missing file is an empty
    /// config. Read fresh each time, so a file the user saved by hand counts.
    fn load_file(&self) -> Result<ConfigFile, String> {
        // No parser message: it would quote the offending line, which may
        // be a secret.
        ConfigFile::load(Some(&self.config_path)).map_err(|_| {
            format!(
                "The config file {} can't be read or parsed. Fix it and reload.",
                self.config_path.display()
            )
        })
    }
}

/// Where a value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Not set: the setup can fill it in.
    Missing,
    /// Set by a CLI flag or the environment: read-only, never written.
    Env,
    /// Set in the config file, or (for the admin) in the database.
    Done,
    /// Not set, and the setup doesn't ask for it: the system config is
    /// already complete, so only the admin is created.
    NotNeeded,
}

impl Source {
    fn of(cli: bool, file: bool) -> Self {
        if cli {
            Self::Env
        } else if file {
            Self::Done
        } else {
            Self::Missing
        }
    }

    fn missing(self) -> bool {
        self == Self::Missing
    }

    /// The state of a step made of several values: missing if any is, `Env`
    /// if all come from the environment.
    fn combine(parts: &[Self]) -> Self {
        if parts.iter().any(|p| p.missing()) {
            Self::Missing
        } else if parts.iter().all(|p| *p == Self::Env) {
            Self::Env
        } else {
            Self::Done
        }
    }
}

/// What is set and what isn't, from CLI/environment, config file and database.
struct Snapshot {
    file: ConfigFile,
    /// The CLI/environment values, with the stored JWT secret filled in when
    /// the CLI, environment and file leave it unset (ADR 0028).
    cli: CliArgs,
    file_exists: bool,
    /// Whether the system config is incomplete, so the setup writes a file.
    /// If not, base_url, reload_db_token and metrics_token are `NotNeeded`
    /// when unset.
    needs_file: bool,
    base_url: Source,
    smtp_server: Source,
    smtp_user: Source,
    smtp_password: Source,
    /// Whether CLI, environment or file provide all of the SMTP settings, so
    /// the stored ones and the wizard's input aren't used.
    smtp_configured: bool,
    jwt_secret: Source,
    reload_db_token: Source,
    metrics_token: Source,
    admin: Source,
}

impl Snapshot {
    async fn take(env: &SetupEnv) -> Result<Self, String> {
        let file = env.load_file()?;
        let cli = &env.cli;
        let nb = |v: &Option<String>| non_blank(v.clone()).is_some();
        let admin = admin_user::system_admin_exists(&env.db)
            .await
            .map_err(|e| format!("Couldn't read the database: {e}"))?;
        let stored = system_settings::get(&env.db)
            .await
            .map_err(|e| format!("Couldn't read the database: {e}"))?;
        let stored_jwt = stored.jwt_secret.clone();
        let stored_smtp = stored.smtp().is_some();
        let smtp_in = |c: &Option<String>, f: &Option<String>| nb(c) || nb(f);
        let smtp_configured = smtp_in(&cli.smtp_server, &file.smtp.server)
            && smtp_in(&cli.smtp_username, &file.smtp.user)
            && smtp_in(&cli.smtp_password, &file.smtp.password);
        let mut effective = cli.clone();
        if !nb(&cli.jwt_secret) && !nb(&file.auth.jwt_secret) {
            effective.jwt_secret = non_blank(stored_jwt);
        }
        let jwt_secret = Source::of(
            nb(&cli.jwt_secret),
            nb(&file.auth.jwt_secret) || effective.jwt_secret.is_some(),
        );
        // The secret lives in the database, so lacking it doesn't make the
        // setup write a config file.
        let mut for_file_check = effective.clone();
        for_file_check
            .jwt_secret
            .get_or_insert_with(|| "pending".to_string());
        // SMTP is optional now, so it can't tell an incomplete config any more.
        // What a first run always lacked still does: no SMTP and no base_url in
        // the file. Then the wizard still asks for the base_url and the tokens
        // and writes the file (without [smtp], #472).
        let file_exists = env.config_path.exists();
        let first_run = !smtp_configured && file.server.base_url.is_none();
        let needs_file = first_run || Settings::resolve(for_file_check, file.clone()).is_err();
        // With a complete system config the setup writes nothing, so what
        // is unset stays unset instead of "missing".
        let unneeded = |s: Source| {
            if !needs_file && s.missing() {
                Source::NotNeeded
            } else {
                s
            }
        };
        Ok(Self {
            needs_file,
            file_exists,
            base_url: unneeded(Source::of(
                cli.base_url.is_some(),
                file.server.base_url.is_some(),
            )),
            smtp_server: Source::of(nb(&cli.smtp_server), nb(&file.smtp.server) || stored_smtp),
            smtp_user: Source::of(nb(&cli.smtp_username), nb(&file.smtp.user) || stored_smtp),
            smtp_password: Source::of(
                nb(&cli.smtp_password),
                nb(&file.smtp.password) || stored_smtp,
            ),
            smtp_configured,
            jwt_secret,
            reload_db_token: unneeded(Source::of(
                nb(&cli.reload_db_token),
                nb(&file.server.reload_db_token),
            )),
            metrics_token: unneeded(Source::of(
                cli.metrics_token.as_deref().is_some_and(|t| !t.is_empty()),
                file.server
                    .metrics_token
                    .as_deref()
                    .is_some_and(|t| !t.is_empty()),
            )),
            admin: if admin { Source::Done } else { Source::Missing },
            cli: effective,
            file,
        })
    }
}

#[derive(Serialize)]
pub struct StepStatus {
    pub state: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<serde_json::Value>,
}

#[derive(Serialize)]
pub struct Steps {
    pub base_url: StepStatus,
    pub smtp: StepStatus,
    pub secrets: StepStatus,
    pub admin: StepStatus,
}

/// The status of the setup. It holds states only, never values.
#[derive(Serialize)]
pub struct Status {
    /// Whether the completion writes a config file. If not, the system
    /// config is complete and only the admin is created.
    pub writes_config: bool,
    /// `will_write`, `not_needed`, or `exists_incomplete`: a file is already
    /// at `config_path` and lacks settings, so the setup can't write one.
    pub config: &'static str,
    pub config_path: PathBuf,
    pub steps: Steps,
    /// The representative groups the completion can add, each on request.
    pub representative_presets: &'static [federation_representatives::Preset],
}

fn step(state: Source, fields: Option<serde_json::Value>) -> StepStatus {
    StepStatus { state, fields }
}

/// # Errors
/// If the config file is broken or the database can't be read.
pub async fn status(env: &SetupEnv) -> Result<Status, String> {
    let s = Snapshot::take(env).await?;
    let smtp = [s.smtp_server, s.smtp_user, s.smtp_password];
    let secrets = [s.jwt_secret, s.reload_db_token];
    Ok(Status {
        writes_config: s.needs_file,
        config: match (s.needs_file, s.file_exists) {
            (false, _) => "not_needed",
            (true, true) => "exists_incomplete",
            (true, false) => "will_write",
        },
        config_path: absolute(&env.config_path),
        steps: Steps {
            base_url: step(s.base_url, None),
            smtp: step(
                Source::combine(&smtp),
                Some(serde_json::json!({
                    "server": s.smtp_server, "user": s.smtp_user, "password": s.smtp_password,
                })),
            ),
            secrets: step(
                Source::combine(&secrets),
                Some(serde_json::json!({
                    "jwt_secret": s.jwt_secret,
                    "reload_db_token": s.reload_db_token,
                    // Opt-in: doesn't count towards the step's state.
                    "metrics_token": s.metrics_token,
                })),
            ),
            admin: step(s.admin, None),
        },
        representative_presets: federation_representatives::PRESETS,
    })
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SmtpInput {
    pub server: String,
    pub user: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct TestMailInput {
    #[serde(default)]
    pub smtp: SmtpInput,
    pub to: String,
}

/// Sends a test mail with the effective SMTP settings: what the environment
/// or the file already sets, and the input for the rest.
///
/// # Errors
/// The reason the mail wasn't sent, as text for the user.
pub async fn test_mail(env: &SetupEnv, input: TestMailInput) -> Result<(), String> {
    let file = env.load_file()?;
    let cli = &env.cli;
    // Stored credentials only go to a stored server; with a server from the
    // input, the credentials come from the input too.
    let stored_server =
        non_blank(cli.smtp_server.clone()).or_else(|| non_blank(file.smtp.server.clone()));
    let pick = |cli: &Option<String>, file: &Option<String>, input: &str| {
        let stored = if stored_server.is_some() {
            non_blank(cli.clone()).or_else(|| non_blank(file.clone()))
        } else {
            None
        };
        stored.or_else(|| non_blank(Some(input.to_string())))
    };
    let server = stored_server
        .clone()
        .or_else(|| non_blank(Some(input.smtp.server.clone())));
    let user = pick(&cli.smtp_username, &file.smtp.user, &input.smtp.user);
    let password = pick(
        &cli.smtp_password,
        &file.smtp.password,
        &input.smtp.password,
    );
    let (Some(server), Some(user), Some(password)) = (server, user, password) else {
        return Err("SMTP server, user and password are needed for a test mail.".into());
    };
    let mailer = build_mailer(&server, &user, &password)?;
    let sent = tokio::time::timeout(
        TEST_MAIL_TIMEOUT,
        mailer.send_text(
            input.to.trim(),
            "Testmail der Ersteinrichtung",
            "Diese Mail bestätigt, dass der Mailversand des Servers funktioniert.",
        ),
    )
    .await;
    match sent {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(scrub(&e.to_string(), &[&password])),
        Err(_) => Err("The mail server didn't answer in time.".into()),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AdminInput {
    pub name: String,
    pub email: String,
    pub password: String,
    pub password_repeat: String,
}

/// What the wizard submits. Only what a step still misses is used.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CompleteInput {
    pub base_url: String,
    pub smtp: SmtpInput,
    /// Opt in to a generated metrics token.
    pub metrics: bool,
    pub admin: AdminInput,
    /// Names of the preset representative groups to add.
    pub representative_presets: Vec<String>,
}

/// What a completion did.
#[derive(Serialize)]
pub struct Completed {
    /// Shown once, if the user opted in and it was generated.
    pub metrics_token: Option<String>,
    pub config_written: bool,
    pub config_path: PathBuf,
    /// Always false: the server switched into normal mode in this process.
    /// (If the switch fails, the completion is an error instead.)
    pub restart_required: bool,
    /// Where the browser goes next: the competition step of setup mode.
    pub redirect: &'static str,
    /// The new admin's session cookie, signed with the new secret. Not part
    /// of the JSON body; the route sets it. Empty if no admin was created.
    #[serde(skip)]
    pub session: Option<CookieJar>,
}

/// The page after the setup: import or create the competition.
const AFTER_SETUP: &str = "/admin-competition";

pub enum CompleteError {
    AlreadyDone,
    /// The input is invalid; nothing was written.
    Invalid(Vec<String>),
    /// The config file can't be written; its content is for the user to save
    /// at `path`. Nothing was written and no admin was created.
    Conflict {
        reason: &'static str,
        path: PathBuf,
        content: String,
        /// A file is already there: `content` is only the missing settings,
        /// to add to it, not a replacement.
        partial: bool,
    },
    Failed(String),
}

/// The values the setup writes into a new config file.
#[derive(Default)]
struct ToWrite {
    base_url: Option<String>,
    reload_db_token: Option<String>,
    metrics_token: Option<String>,
}

/// 32 random bytes as base64url without padding.
fn random_token() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system has no source of randomness");
    let mut out = String::with_capacity(43);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

fn toml_string(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

/// The config file: the values to write, and the rest of
/// `config.example.toml` commented out.
fn render(w: &ToWrite) -> String {
    let mut out = String::from(
        "# System config, written by the first-run setup.\n\
         #\n\
         # Every setting can also be set by a CLI flag or environment variable, which take\n\
         # precedence over this file; see config.example.toml.\n\
         #\n\
         # The admin was created by the first-run setup and lives in the database, not in\n\
         # this file.\n",
    );
    let line = |out: &mut String, key: &str, value: &Option<String>| {
        if let Some(value) = value {
            out.push_str(&format!("{key} = {}\n", toml_string(value)));
        }
    };
    out.push_str("\n[server]\n");
    line(&mut out, "base_url", &w.base_url);
    line(&mut out, "reload_db_token", &w.reload_db_token);
    if w.metrics_token.is_some() {
        line(&mut out, "metrics_token", &w.metrics_token);
    } else {
        out.push_str("# metrics_token = \"…\"                              # METRICS_TOKEN\n");
    }
    out.push_str(
        "# http_address = \"127.0.0.1:3000\"                    # HTTP_ADDRESS\n\
         # data_path = \"./data\"                               # DATA_PATH\n\
         # insecure_cookies = false                           # INSECURE_COOKIES\n\
         # local_player = \"Halle\"                             # LOCAL_PLAYER\n",
    );
    out.push_str(
        "\n[database]\n# url = \"sqlite://./db.sqlite?mode=rwc\"              # DATABASE_URL\n",
    );
    // The wizard keeps SMTP in the database's system settings (ADR 0028).
    out.push_str(
        "\n# [smtp]                                            # SMTP_SERVER, SMTP_USER, SMTP_PASSWORD\n\
         # (kept in the database; set it here only to override the stored settings)\n",
    );
    // The JWT secret lives in the database's system settings (ADR 0028).
    out.push_str(
        "\n[auth]\n# jwt_secret = \"…\"                                   # JWT_SECRET (kept in the database)\n",
    );
    out
}

/// Fills what `base` leaves unset with the values of `add`.
fn overlay(mut base: ConfigFile, add: ConfigFile) -> ConfigFile {
    base.server.base_url = base.server.base_url.or(add.server.base_url);
    base.server.reload_db_token = base.server.reload_db_token.or(add.server.reload_db_token);
    base.server.metrics_token = base.server.metrics_token.or(add.server.metrics_token);
    base.smtp.server = base.smtp.server.or(add.smtp.server);
    base.smtp.user = base.smtp.user.or(add.smtp.user);
    base.smtp.password = base.smtp.password.or(add.smtp.password);
    base.auth.jwt_secret = base.auth.jwt_secret.or(add.auth.jwt_secret);
    base
}

enum WriteError {
    Exists,
    Other(std::io::Error),
}

/// Writes `content` to `path` (mode 0600) atomically, never replacing an
/// existing file: a temp file next to it is hard-linked to `path`, which
/// fails if `path` exists. (A rename would replace it.) A filesystem without
/// hard links fails as `Other`, and the setup offers the content instead.
fn write_new_file(path: &Path, content: &str) -> Result<(), WriteError> {
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(WriteError::Exists);
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = path.with_file_name(format!(".{name}.{}.tmp", &random_token()[..12]));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let result = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        std::fs::hard_link(&temp, path)
    })();
    let _ = std::fs::remove_file(&temp);
    result.map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => WriteError::Exists,
        _ => WriteError::Other(e),
    })
}

/// What the handover would refuse, found without writing anything: the SMTP
/// setting, a present competition file, and the photos client.
async fn preflight(settings: &Settings) -> Vec<String> {
    let mut errors = Vec::new();
    if let Some(smtp) = settings.smtp()
        && let Err(e) = build_mailer(&smtp.server, &smtp.user, &smtp.password)
    {
        errors.push(format!("smtp: {e}"));
    }
    if let Some(path) = &settings.competition_file
        && let Err(e) = seed::check_file(path).await
    {
        errors.push(format!(
            "competition: {}",
            scrub(
                &e,
                &[
                    settings.smtp_password.as_deref().unwrap_or_default(),
                    &settings.jwt_secret
                ]
            )
        ));
    }
    if let Err(e) = crate::photos::Photos::new() {
        errors.push(format!("photos: {}", scrub(&e, &[])));
    }
    errors
}

/// Completes the setup behind one lock; see ADR 0011 for the order.
pub async fn complete(
    state: &SetupState,
    input: CompleteInput,
) -> Result<Completed, CompleteError> {
    let mut done = state.completion.lock().await;
    if *done {
        return Err(CompleteError::AlreadyDone);
    }
    let env = &state.env;
    let snap = Snapshot::take(env).await.map_err(CompleteError::Failed)?;
    let mut errors = Vec::new();

    // The JWT secret goes to the database, so it's generated whether or not
    // a config file is written.
    let generated_jwt = snap.jwt_secret.missing().then(random_token);
    let mut cli = snap.cli.clone();
    if let Some(secret) = &generated_jwt {
        cli.jwt_secret = Some(secret.clone());
    }

    // 1. Validate everything in memory.
    for name in &input.representative_presets {
        if !federation_representatives::PRESETS
            .iter()
            .any(|p| p.name == *name)
        {
            errors.push(format!("representative_presets: no preset {name}"));
        }
    }
    let mut write = ToWrite::default();
    let mut resolved = None;
    if !snap.needs_file {
        // The status says these aren't needed, so they aren't silently dropped.
        if !input.base_url.trim().is_empty() {
            errors.push("base_url: not needed, the system config is already complete".to_string());
        }
        if input.metrics {
            errors.push("metrics: not needed, the system config is already complete".to_string());
        }
        resolved = Settings::resolve(cli.clone(), snap.file.clone()).ok();
    }
    if snap.needs_file {
        if snap.base_url.missing() {
            match input.base_url.trim().parse::<Url>() {
                Ok(url) if matches!(url.scheme(), "http" | "https") && url.has_host() => {
                    write.base_url = Some(url.to_string());
                }
                _ => errors.push("base_url: needs an http(s) URL".to_string()),
            }
        }
        if snap.reload_db_token.missing() {
            write.reload_db_token = Some(random_token());
        }
        if input.metrics && snap.metrics_token.missing() {
            write.metrics_token = Some(random_token());
        }
    }
    // SMTP is optional: no input at all skips it. What is given goes to the
    // database, unless CLI, environment or file already provide it.
    let smtp_to_store = {
        let i = &input.smtp;
        let given = [&i.server, &i.user, &i.password].map(|v| !v.trim().is_empty());
        if !given.contains(&true) {
            None
        } else if snap.smtp_configured {
            errors.push(
                "smtp: not needed, the CLI, the environment or the config file set it".to_string(),
            );
            None
        } else if given.contains(&false) {
            errors.push(
                "smtp: server, user and password are needed together, or none to skip".to_string(),
            );
            None
        } else {
            // The password keeps its spaces.
            let smtp = SmtpSettings {
                server: i.server.trim().to_string(),
                user: i.user.trim().to_string(),
                password: i.password.clone(),
            };
            match build_mailer(&smtp.server, &smtp.user, &smtp.password) {
                Ok(_) => Some(smtp),
                Err(e) => {
                    errors.push(format!("smtp: {e}"));
                    None
                }
            }
        }
    };
    let mut admin = None;
    if snap.admin.missing() {
        let a = &input.admin;
        let name = a.name.trim();
        let email = a.email.trim();
        if name.is_empty() {
            errors.push("admin.name: is required".to_string());
        }
        if email.parse::<lettre::Address>().is_err() {
            errors.push("admin.email: needs an email address".to_string());
        } else if admin_user::email_in_use(&env.db, email)
            .await
            .map_err(|e| CompleteError::Failed(format!("Couldn't read the database: {e}")))?
        {
            errors.push("admin.email: is already used by another user".to_string());
        }
        if a.password != a.password_repeat {
            errors.push("admin.password_repeat: the passwords differ".to_string());
        } else if let Err(e) = check_password(&a.password) {
            errors.push(format!("admin.password: {e}"));
        }
        admin = Some((name.to_string(), email.to_string(), a.password.clone()));
    }
    let mut content = None;
    if snap.needs_file && errors.is_empty() {
        let rendered = render(&write);
        // What the file will say must resolve to complete settings.
        let settings = ConfigFile::parse(&rendered)
            // No parser message: it quotes the offending line, which may be a secret.
            .map_err(|_| "the written config doesn't parse".to_string())
            .and_then(|parsed| Settings::resolve(cli.clone(), overlay(snap.file.clone(), parsed)));
        match settings {
            Ok(settings) => resolved = Some(settings),
            Err(e) => errors.push(scrub(&e, &[&input.smtp.password])),
        }
        content = Some(rendered);
    }
    // Everything the handover can refuse without side effects is checked
    // now, so bad input fails before anything is saved.
    if errors.is_empty()
        && let Some(settings) = &resolved
    {
        errors.extend(preflight(settings).await);
    }
    if !errors.is_empty() {
        return Err(CompleteError::Invalid(errors));
    }

    if snap.needs_file && snap.file_exists {
        // Known now; no need to hash a password first.
        return Err(CompleteError::Conflict {
            reason: "exists",
            partial: true,
            path: absolute(&env.config_path),
            content: content.unwrap_or_default(),
        });
    }

    // Hashing is slow; do it before anything is written.
    let hashed = match admin {
        Some((name, email, password)) => {
            let hash = tokio::task::spawn_blocking(move || password_auth::generate_hash(password))
                .await
                .map_err(|e| CompleteError::Failed(e.to_string()))?;
            Some((name, email, hash))
        }
        None => None,
    };

    // 2. The config file, if one is needed.
    let path = absolute(&env.config_path);
    if let Some(content) = content {
        let reason = match write_new_file(&path, &content) {
            Ok(()) => None,
            Err(WriteError::Exists) => Some("exists"),
            Err(WriteError::Other(e)) => {
                warn!("Couldn't write the config file {}: {e}", path.display());
                Some("not_writable")
            }
        };
        if let Some(reason) = reason {
            return Err(CompleteError::Conflict {
                reason,
                partial: snap.file_exists,
                path,
                content,
            });
        }
        info!("Wrote the config file {}", path.display());
    }

    // The generated JWT secret, into the database's system settings.
    if let Some(secret) = &generated_jwt {
        system_settings::set_jwt_secret(&env.db, secret)
            .await
            .map_err(|e| CompleteError::Failed(format!("Couldn't store the JWT secret: {e}")))?;
        info!("Stored a generated JWT secret in the system settings");
    }

    if let Some(smtp) = &smtp_to_store {
        system_settings::set_smtp(&env.db, Some(smtp))
            .await
            .map_err(|e| CompleteError::Failed(format!("Couldn't store the SMTP settings: {e}")))?;
        info!("Stored the SMTP settings in the system settings");
    }

    // 3. The admin. A failure leaves what the trigger rule already covers:
    // the next start (or status) shows only the admin as missing.
    let mut admin_id = None;
    if let Some((name, email, hash)) = hashed {
        admin_id = admin_user::create_admin_with_hash(&env.db, &name, &email, &hash)
            .await
            .map_err(|e| CompleteError::Failed(format!("Couldn't create the admin: {e}")))?;
        info!("Created the admin {email}");
    }
    for name in &input.representative_presets {
        federation_representatives::add_preset(&env.db, name)
            .await
            .map_err(|e| {
                CompleteError::Failed(format!("Couldn't add the representative group {name}: {e}"))
            })?;
        info!("Added the representative group {name}");
    }

    // 4. The token file goes away; the setup is done. Setup endpoints
    // answer "already done" from here on, and the gate keeps answering 503
    // until the normal server is built.
    state.finish();
    *done = true;

    // 5. The handover into normal mode.
    state.set_handover(Handover::Switching);
    let session = match hand_over(state, admin_id).await {
        Ok(session) => {
            state.set_handover(Handover::Done);
            session
        }
        Err(e) => {
            state.set_handover(Handover::Failed);
            // `e` is scrubbed by `hand_over`.
            warn!("Couldn't switch into normal mode: {e}");
            return Err(CompleteError::Failed(format!(
                "The setup is saved, but the server couldn't switch into normal mode: {e}. \
                 Restart the server."
            )));
        }
    };
    Ok(Completed {
        metrics_token: write.metrics_token,
        config_written: snap.needs_file,
        config_path: path,
        restart_required: false,
        redirect: AFTER_SETUP,
        session,
    })
}

/// Builds the normal server the way a start does, with the settings the
/// config file and the CLI/environment now give, and swaps it in. Returns
/// the new admin's session cookie, signed with the new secret.
async fn hand_over(
    state: &SetupState,
    admin_id: Option<UserId>,
) -> Result<Option<CookieJar>, String> {
    let env = &state.env;
    let file = env.load_file()?;
    let cli = system_settings::resolve_jwt_secret(&env.db, env.cli.clone(), &file)
        .await
        .map_err(|e| format!("Couldn't read the system settings: {e}"))?;
    let settings = Settings::resolve(cli, file)?;
    // Errors and warnings may quote settings; they must not show secrets.
    let secrets = [
        settings.smtp_password.clone().unwrap_or_default(),
        settings.jwt_secret.clone(),
    ];
    let clean = |text: &str| scrub(text, &[&secrets[0], &secrets[1]]);
    for warning in &settings.warnings {
        warn!("{}", clean(warning));
    }
    let report = seed::apply_settings(&env.db, &settings)
        .await
        .map_err(|e| clean(&e))?;
    let normal = startup::build(
        env.db.clone(),
        settings,
        &report,
        &super::config_dir(Some(&env.config_path)),
    )
    .await
    .map_err(|e| clean(&e.to_string()))?;
    let session = match admin_id {
        Some(id) => Some(
            normal
                .jwt
                .add_jwt_cookie(CookieJar::new(), id)
                .map_err(|e| e.to_string())?,
        ),
        None => None,
    };
    state.switch_to(normal.server.router());
    info!("Switched into normal mode");
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_hides_url_credentials_and_known_secrets() {
        assert_eq!(
            scrub("bad smtp://max:hunter2@mail.example.org:25/x done", &[]),
            "bad smtp://***@mail.example.org:25/x done"
        );
        assert_eq!(scrub("smtps://max:p@ss@host", &[]), "smtps://***@host");
        assert_eq!(
            scrub("https://example.org/a@b", &[]),
            "https://example.org/a@b"
        );
        assert_eq!(scrub("a://x:y@h b://u:v@i", &[]), "a://***@h b://***@i");
        assert_eq!(
            scrub("the secret is s3cret", &["s3cret", ""]),
            "the secret is ***"
        );
    }

    #[test]
    fn random_tokens_are_43_url_safe_characters() {
        let a = random_token();
        assert_eq!(a.len(), 43);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
        assert_ne!(a, random_token());
    }
}
