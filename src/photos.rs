//! Photos for the info board: the newest image of a Nextcloud folder (or a
//! local one) after each act, random recent ones in breaks. The music
//! control previews the newest one.
//!
//! The source is a competition setting (`[competition.photos]`, ADR 0005).
//! Every [`POLL_EVERY`] the competition's photo settings are read, and while
//! there's a source, its whole folder tree is listed:
//! - a folder in a Nextcloud account over WebDAV,
//!   `https://cloud…/remote.php/dav/files/<user>/<path>`, with the user and an
//!   app password;
//! - a Nextcloud share link, `https://cloud…/s/<token>`, with the share's
//!   password if it has one (logged in as a browser would, where Nextcloud
//!   refuses it as basic auth);
//! - any other WebDAV folder, or a local folder (e.g. one the Nextcloud
//!   desktop client keeps in sync).
//!
//! Instead of typing a folder's address, the competition can name a saved
//! Nextcloud login and a folder in it ([`PhotosLogin`]).
//!
//! From Nextcloud the images come scaled down by its preview API where
//! possible, else as they are. The newest few are kept in memory.
//!
//! The info board only shows photos of the source's folder and its direct
//! subfolders, so a deeper folder never appears in the hall by surprise; to
//! link as Kürfotos there are all of them.
//!
//! The listing is a cache. Nextcloud changes a folder's ETag whenever anything
//! below it changes, so a folder is only listed again when the ETag its parent
//! reports differs; an unchanged tree costs one request. Other WebDAV servers'
//! folder ETags may ignore deeper changes and are not trusted. Local folders
//! are walked each time, without following symlinked folders.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use axum::body::Bytes;
use percent_encoding::percent_decode_str;
use reqwest::{
    Method, StatusCode,
    header::{CONTENT_TYPE, COOKIE, HeaderMap, HeaderName, HeaderValue},
};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc2822};
use tokio::task::JoinSet;
use tracing::{info, warn};
use url::Url;
use utoipa::ToSchema;

use crate::{
    competition::Competition,
    kuerfotos,
    reloadable_sqlite::ReloadableSqlite,
    video_download::{FetchError, Fetcher, IpPolicy, Profile, read_limited},
};
use uuid::Uuid;

/// How long a connection test or a folder listing may take.
pub const TEST_TIMEOUT: Duration = Duration::from_secs(20);
/// How often the source is listed.
pub const POLL_EVERY: Duration = Duration::from_secs(5);
/// How many of the newest photos breaks choose from.
const RECENT: usize = 30;
/// How many photos a page of the Kürfoto picker has.
pub const PAGE: usize = 100;
/// The most folders listed; breadth first, so the deepest are left out.
const MAX_FOLDERS: usize = 2000;
/// How many folders are listed at once.
const PARALLEL_LISTINGS: usize = 4;
/// How many images are kept in memory.
const CACHED_IMAGES: usize = 8;
/// The longest side of the images fetched through Nextcloud's preview API.
const PREVIEW_SIZE: u32 = 1920;

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
  <d:prop>
    <d:getlastmodified/>
    <d:getcontenttype/>
    <d:resourcetype/>
    <d:getetag/>
    <oc:fileid/>
  </d:prop>
</d:propfind>"#;

/// Where the photos come from, as the competition sets it
/// (`[competition.photos]`).
#[derive(Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PhotosSettings {
    /// A WebDAV URL, a Nextcloud share link or a local folder.
    pub source: String,
    /// Nextcloud user for a WebDAV folder.
    #[serde(default)]
    pub user: Option<String>,
    /// Nextcloud app password for a WebDAV folder, or a share link's
    /// password.
    #[serde(default)]
    pub password: Option<String>,
}

impl std::fmt::Debug for PhotosSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotosSettings")
            .field("source", &self.source)
            .field("user", &self.user)
            .field("password", &crate::redacted::Redacted(&self.password))
            .finish()
    }
}

impl PhotosSettings {
    /// Checks that the source is a folder path, a WebDAV URL or a share
    /// link with a token.
    pub fn check(&self) -> Result<(), String> {
        Source::parse(self).map(|_| ())
    }

    /// Without a typed password, that of `stored` where it goes to the same
    /// place as before: a WebDAV folder of the same server and account, or the
    /// same share link. A folder elsewhere is refused, so the stored password
    /// neither reaches another server nor gets lost.
    pub fn keep_password(mut self, stored: Option<&Self>) -> Result<Password, PasswordMoved> {
        let kept = |settings| Ok(Password::Settled(settings));
        let Some(stored) = stored.filter(|_| self.password.is_none()) else {
            return kept(self);
        };
        let Ok(Source::WebDav {
            folder: old,
            auth: Some(Auth::Basic(_, password)),
            preview: old_preview,
        }) = Source::parse(stored)
        else {
            return kept(self);
        };
        if password.is_empty() {
            return kept(self);
        }
        let old_is_share = matches!(old_preview, Preview::Share { .. });
        let same = match Source::parse(&self) {
            Ok(Source::WebDav {
                preview: Preview::Share { .. },
                ..
            }) => {
                if source_key(&stored.source) != source_key(&self.source) {
                    return Ok(Password::NoneForShare(self));
                }
                true
            }
            Ok(Source::WebDav { folder, .. }) => {
                !old_is_share && folder.origin() == old.origin() && self.user == stored.user
            }
            // A local folder needs none; an invalid source is refused anyway.
            _ => return kept(self),
        };
        if !same {
            return Err(PasswordMoved);
        }
        self.password.clone_from(&stored.password);
        kept(self)
    }
}

/// What [`PhotosSettings::keep_password`] gives.
pub enum Password {
    Settled(PhotosSettings),
    /// Another share link than the stored password's, which it may not need.
    NoneForShare(PhotosSettings),
}

/// The stored password is for another server or user.
#[derive(Debug)]
pub struct PasswordMoved;

/// Whether the URL holds a user or password, which it mustn't.
pub fn has_userinfo(source: &str) -> bool {
    Url::parse(source).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && (!url.username().is_empty() || url.password().is_some())
    })
}

pub const USERINFO: &str =
    "Benutzer und Passwort gehören in die Felder „Benutzer“ und „Passwort“, nicht in die Adresse.";

/// What identifies a source: a URL however it's written (encoding, a slash at
/// the end), so hidden and linked photos survive e.g. switching a typed address
/// to a login for the same folder.
pub(crate) fn source_key(source: &str) -> String {
    match Url::parse(source) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => percent_decode_str(url.as_str())
            .decode_utf8_lossy()
            .trim_end_matches('/')
            .to_owned(),
        _ => source.to_owned(),
    }
}

/// A saved Nextcloud login (a profile of the video qualification) and a folder
/// in its account, as the photo source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PhotosLogin {
    pub profile_id: Uuid,
    /// Below the account's root, e.g. `Fotos/Freitag`; empty for the root.
    pub folder: String,
}

impl PhotosLogin {
    /// The folder without extra slashes; `None` for a path leaving it.
    pub fn normalized(mut self) -> Option<Self> {
        let parts: Vec<&str> = self
            .folder
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect();
        if parts.contains(&"..") {
            return None;
        }
        self.folder = parts.join("/");
        Some(self)
    }
}

/// The source `login` stands for; `None` without its profile.
pub async fn login_settings(
    db: impl sqlx::SqliteExecutor<'_>,
    login: &PhotosLogin,
) -> sqlx::Result<Option<PhotosSettings>> {
    let profile: Option<(String, String, String)> = sqlx::query_as(
        "SELECT instance_url, username, app_password FROM nextcloud_profiles WHERE id = ?",
    )
    .bind(login.profile_id)
    .fetch_optional(db)
    .await?;
    Ok(profile.and_then(|(instance_url, username, app_password)| {
        let profile = Profile {
            instance_url,
            username,
            app_password,
        };
        Some(PhotosSettings {
            source: profile.folder_url(&login.folder)?,
            user: Some(profile.username),
            password: Some(profile.app_password),
        })
    }))
}

/// The source the current competition's photos come from.
pub async fn current_settings(db: &sqlx::SqlitePool) -> sqlx::Result<Option<PhotosSettings>> {
    let Some(competition) = Competition::current(db).await? else {
        return Ok(None);
    };
    match &competition.photos_login {
        Some(login) => login_settings(db, login).await,
        None => Ok(competition.photos),
    }
}

/// What a connection test found.
pub struct Found {
    pub photos: usize,
    /// The tree is too big to list it all in time.
    pub partial: bool,
}

/// How a WebDAV request is authorized.
#[derive(Debug, Clone, PartialEq)]
enum Auth {
    Basic(String, String),
    /// The session of a share's web login.
    Session(HeaderValue),
}

impl Auth {
    fn apply(auth: Option<&Self>, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match auth {
            Some(Self::Basic(user, password)) => request.basic_auth(user, Some(password)),
            Some(Self::Session(cookie)) => request.header(COOKIE, cookie),
            None => request,
        }
    }
}

// There's only one per server, so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
enum Source {
    Local(PathBuf),
    WebDav {
        folder: Url,
        auth: Option<Auth>,
        preview: Preview,
    },
}

/// How Nextcloud scales an image down.
#[derive(Debug, Clone, PartialEq)]
enum Preview {
    /// A folder in an account: `index.php/core/preview?fileId=…`.
    Account {
        base: Url,
    },
    /// A share link: `index.php/apps/files_sharing/publicpreview/<token>`.
    Share {
        base: Url,
        token: String,
    },
    None,
}

impl Source {
    fn parse(settings: &PhotosSettings) -> Result<Self, String> {
        let source = settings.source.trim();
        if source.is_empty() {
            return Err("The photo source is empty".to_owned());
        }
        if !(source.starts_with("http://") || source.starts_with("https://")) {
            return Ok(Self::Local(PathBuf::from(source)));
        }
        let url = Url::parse(source).map_err(|_| "Invalid photo source URL".to_owned())?;
        // They'd be shown and logged with the address.
        if has_userinfo(source) {
            return Err(USERINFO.to_owned());
        }
        let path = url.path().to_owned();
        let auth = settings
            .user
            .clone()
            .map(|user| Auth::Basic(user, settings.password.clone().unwrap_or_default()));
        // Nextcloud may live in a subfolder, e.g. https://example.org/cloud/.
        let base_at = |marker: &str| {
            path.find(marker).map(|at| {
                let mut base = url.clone();
                base.set_path(&path[..at + 1]);
                base.set_query(None);
                base
            })
        };
        if let Some(at) = path.find("/s/").filter(|_| !path.contains(".php/dav")) {
            let token = path[at + 3..].trim_end_matches('/').to_owned();
            let base = base_at("/index.php/s/")
                .or_else(|| base_at("/s/"))
                .expect("found");
            if token.is_empty() || token.contains('/') {
                return Err(format!("No share token in {source}"));
            }
            // Public shares over WebDAV: the token is the user.
            let folder = base.join("public.php/webdav/").map_err(|e| e.to_string())?;
            let password = settings.password.clone().unwrap_or_default();
            return Ok(Self::WebDav {
                folder,
                auth: Some(Auth::Basic(token.clone(), password)),
                preview: Preview::Share { base, token },
            });
        }
        let mut folder = url.clone();
        if !folder.path().ends_with('/') {
            folder.set_path(&format!("{path}/"));
        }
        let preview = match base_at("/remote.php/") {
            Some(base) => Preview::Account { base },
            None => Preview::None,
        };
        Ok(Self::WebDav {
            folder,
            auth,
            preview,
        })
    }
}

/// A photo in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Photo {
    /// The folder below the source, e.g. `Freitag/Kamera 1`; empty for the
    /// source's folder itself.
    folder: String,
    /// Stable while the file doesn't change.
    id: String,
    /// The local path, or the WebDAV href.
    location: String,
    modified: OffsetDateTime,
    content_type: String,
    /// Nextcloud's file id, for its preview API.
    file_id: Option<String>,
}

impl Photo {
    fn new(
        folder: String,
        location: String,
        modified: OffsetDateTime,
        content_type: String,
        file_id: Option<String>,
    ) -> Self {
        let mut hasher = DefaultHasher::new();
        (&location, modified.unix_timestamp_nanos()).hash(&mut hasher);
        Self {
            folder,
            id: format!("{:016x}", hasher.finish()),
            location,
            modified,
            content_type,
            file_id,
        }
    }

    fn info(&self) -> PhotoInfo {
        PhotoInfo {
            id: self.id.clone(),
            modified: self.modified,
            url: format!("/api/photos/{}", self.id),
            folder: self.folder.clone(),
        }
    }

    /// Where it is in the order of all photos, newest first.
    fn key(&self) -> (i128, &str) {
        (self.modified.unix_timestamp_nanos(), &self.id)
    }

    /// Whether the info board may show it.
    fn on_board(&self) -> bool {
        !self.folder.contains('/')
    }

    /// GIFs can't be linked as Kürfotos.
    fn linkable(&self) -> bool {
        self.content_type != "image/gif"
    }
}

/// Whether `folder` is one of `chosen` or below one; none chosen means all.
fn in_folders(folder: &str, chosen: &[String]) -> bool {
    chosen.is_empty()
        || chosen.iter().any(|chosen| {
            chosen.is_empty()
                || folder
                    .strip_prefix(chosen.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// Where a page of photos ended. Opaque to clients.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    modified: i128,
    id: String,
}

impl std::str::FromStr for Cursor {
    type Err = ();

    fn from_str(cursor: &str) -> Result<Self, Self::Err> {
        let (modified, id) = cursor.split_once('.').ok_or(())?;
        Ok(Self {
            modified: modified.parse().map_err(|_| ())?,
            id: id.to_owned(),
        })
    }
}

impl std::fmt::Display for Cursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.modified, self.id)
    }
}

/// A page of photos, newest first.
#[derive(Debug, Serialize, ToSchema)]
pub struct PhotoPage {
    pub photos: Vec<PhotoInfo>,
    /// The `after` of the next page; none on the last one.
    pub next: Option<String>,
}

/// A folder of the photo source.
#[derive(Debug, PartialEq, Serialize, ToSchema)]
pub struct PhotoFolder {
    /// Below the source, e.g. `Freitag/Kamera 1`; empty for the source's
    /// folder itself.
    pub path: String,
    /// The photos to link in it and below.
    pub photos: usize,
}

/// The folder tree of the photo source.
#[derive(Debug, Serialize, ToSchema)]
pub struct PhotoFolders {
    /// Changes whenever the photos to link do.
    pub revision: String,
    /// Every folder, the source's own included, by path.
    pub folders: Vec<PhotoFolder>,
}

/// A folder as last listed.
#[derive(Debug, Default, PartialEq, Eq)]
struct Folder {
    /// The ETag its parent reported when it was listed.
    etag: Option<String>,
    photos: Vec<Arc<Photo>>,
    subfolders: Vec<Subfolder>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Subfolder {
    /// Below the source.
    path: String,
    /// The local path, or the WebDAV URL.
    location: String,
    etag: Option<String>,
}

/// The listed folders by their path below the source.
type Tree = HashMap<String, Arc<Folder>>;

/// Whether the cached listing still holds, given the ETag the folder's parent
/// reports now.
fn unchanged(cached: &Folder, etag: Option<&str>, trust_etags: bool) -> bool {
    trust_etags && etag.is_some() && cached.etag.as_deref() == etag
}

/// `name` in the folder `parent`, both below the source.
fn child_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

/// A photo as clients see it.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct PhotoInfo {
    pub id: String,
    /// When the file was last changed, e.g. uploaded.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub modified: OffsetDateTime,
    /// Where the image is, e.g. `/api/photos/<id>`.
    pub url: String,
    /// The folder below the photo source, e.g. `Freitag`; empty for the
    /// source's folder itself.
    pub folder: String,
}

/// An image, ready to send.
#[derive(Debug, Clone)]
pub struct Image {
    pub bytes: Bytes,
    pub content_type: String,
}

#[derive(Default)]
struct State {
    /// The settings `source` comes from.
    settings: Option<PhotosSettings>,
    source: Option<Source>,
    /// Counts the changes of the source, so a listing or an image of the
    /// old source isn't kept.
    generation: u64,
    tree: Tree,
    /// The photos of `tree`, newest first.
    photos: Vec<Arc<Photo>>,
    /// Locations of the hidden photos; kept in the database.
    hidden: HashSet<String>,
    images: VecDeque<(String, Image)>,
    error: Option<String>,
}

impl State {
    /// The listed photo `id` and its source, unless it's hidden.
    fn visible_photo(&self, id: &str) -> Option<(&Photo, &Source)> {
        let photo = self.photos.iter().find(|photo| photo.id == id)?;
        (!self.hidden.contains(&photo.location)).then_some((photo, self.source.as_ref()?))
    }

    fn visible(&self) -> impl Iterator<Item = &Photo> {
        self.photos
            .iter()
            .map(|photo| photo.as_ref())
            .filter(|photo| !self.hidden.contains(&photo.location))
    }

    /// Takes a new listing.
    fn take(&mut self, tree: Tree) {
        self.error = None;
        if tree == self.tree {
            return;
        }
        let mut photos: Vec<_> = tree
            .values()
            .flat_map(|folder| folder.photos.iter().cloned())
            .collect();
        photos.sort_by(|a, b| b.key().cmp(&a.key()));
        let newest = |photos: &[Arc<Photo>]| photos.first().map(|p| p.id.clone());
        if newest(&photos) != newest(&self.photos) {
            info!(
                "{} photos, the newest from {:?}",
                photos.len(),
                photos.first().map(|p| p.modified)
            );
        }
        self.tree = tree;
        self.photos = photos;
    }
}

/// The photos of the competition's source; see the module docs.
pub struct Photos {
    http: reqwest::Client,
    state: Mutex<State>,
}

impl Photos {
    /// No photos until [`Photos::configure`] sets a source.
    pub fn new() -> Result<Arc<Self>, String> {
        // reqwest uses rustls without a crypto provider of its own.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        // Nextcloud answers a public share's WebDAV only with this header;
        // other servers ignore it.
        let headers = HeaderMap::from_iter([(
            HeaderName::from_static("x-requested-with"),
            HeaderValue::from_static("XMLHttpRequest"),
        )]);
        let http = reqwest::Client::builder()
            .default_headers(headers)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(Self {
            http,
            state: Mutex::new(State::default()),
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn configured(&self) -> bool {
        self.lock().source.is_some()
    }

    /// Switches to `settings`. A change starts over: the old source's
    /// photos, hidden photos and images are dropped. An invalid source
    /// leaves no source, with the reason as the error. Returns whether the
    /// settings changed.
    pub fn configure(&self, settings: Option<&PhotosSettings>) -> bool {
        let mut state = self.lock();
        if state.settings.as_ref() == settings {
            return false;
        }
        let (source, error) = match settings.map(Source::parse) {
            None => (None, None),
            Some(Ok(source)) => (Some(source), None),
            Some(Err(e)) => (None, Some(e)),
        };
        match (&settings, &error) {
            (None, _) => info!("No photo source; the photos are off"),
            (Some(_), Some(e)) => warn!("{e}; the photos are off"),
            (Some(settings), None) => info!("The photo source is {}", settings.source),
        }
        *state = State {
            settings: settings.cloned(),
            source,
            generation: state.generation + 1,
            error,
            ..State::default()
        };
        true
    }

    /// Follows the competition's photo settings in the background: every
    /// [`POLL_EVERY`] they're read from `db` and the source is listed (see
    /// [`Photos::sync`]).
    pub fn start(self: &Arc<Self>, db: ReloadableSqlite) {
        let photos = self.clone();
        tokio::spawn(async move {
            loop {
                let pool = db.get().await.clone();
                if let Err(e) = photos.sync(&pool).await {
                    warn!("Couldn't list the photos: {e}");
                }
                tokio::time::sleep(POLL_EVERY).await;
            }
        });
    }

    /// Takes the current competition's photo settings (see
    /// [`Photos::configure`]) and lists the source once.
    pub async fn sync(&self, db: &sqlx::SqlitePool) -> Result<(), String> {
        let settings = current_settings(db)
            .await
            .map_err(|e| format!("Couldn't read the photo settings: {e}"))?;
        self.configure(settings.as_ref());
        self.load_hidden(db, settings.as_ref().map(|s| s.source.as_str()))
            .await
            .map_err(|e| format!("Couldn't read the hidden photos: {e}"))?;
        self.refresh().await
    }

    /// Takes the hidden photos of `source` from the database; those of
    /// another source are dropped there.
    async fn load_hidden(
        &self,
        db: &sqlx::SqlitePool,
        source: Option<&str>,
    ) -> Result<(), sqlx::Error> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT source, location FROM hidden_photos")
                .fetch_all(db)
                .await?;
        let key = source.map(source_key);
        let (kept, dropped): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .partition(|(of, _)| Some(source_key(of)) == key);
        let dropped: HashSet<String> = dropped.into_iter().map(|(of, _)| of).collect();
        for of in dropped {
            sqlx::query("DELETE FROM hidden_photos WHERE source = ?")
                .bind(of)
                .execute(db)
                .await?;
        }
        let mut state = self.lock();
        if state.settings.as_ref().map(|s| s.source.as_str()) == source {
            state.hidden = kept.into_iter().map(|(_, location)| location).collect();
        }
        Ok(())
    }

    /// Lists the source once.
    pub async fn refresh(&self) -> Result<(), String> {
        let (mut source, settings, generation, mut old) = {
            let state = self.lock();
            match (&state.source, &state.settings) {
                (Some(source), Some(settings)) => (
                    source.clone(),
                    settings.clone(),
                    state.generation,
                    state.tree.clone(),
                ),
                _ => return Ok(()),
            }
        };
        // A big or slow tree takes a while: the info board's photos don't
        // wait for the deeper folders.
        let early = |old: &Tree, tree: &Tree| {
            let mut state = self.lock();
            if state.generation == generation {
                let mut merged = old.clone();
                merged.extend(tree.clone());
                state.take(merged);
            }
        };
        let mut listed = self.list(&source, &old, |tree| early(&old, tree)).await;
        // A share that refuses its password, or whose session ran out.
        if matches!(listed, Err(FetchError::Unauthorized)) {
            match log_in(&settings).await {
                Ok(Some(logged_in)) => {
                    // Its locations differ from those of basic auth.
                    if !matches!(
                        source,
                        Source::WebDav {
                            auth: Some(Auth::Session(_)),
                            ..
                        }
                    ) {
                        old = Tree::new();
                    }
                    source = logged_in;
                    {
                        let mut state = self.lock();
                        if state.generation == generation {
                            state.source = Some(source.clone());
                        }
                    }
                    listed = self.list(&source, &old, |tree| early(&old, tree)).await;
                }
                Ok(None) => {}
                Err(e) => listed = Err(e),
            }
        }
        let mut state = self.lock();
        if state.generation != generation {
            return Ok(());
        }
        match listed {
            Ok(tree) => {
                state.take(tree);
                Ok(())
            }
            Err(e) => {
                // The photographer sees this too: no address, a share link
                // is a secret. A local path is none.
                let e = match source {
                    Source::Local(dir) => format!("{}: {}", dir.display(), e.connection_message()),
                    Source::WebDav { .. } => e.connection_message(),
                };
                state.error = Some(e.clone());
                Err(e)
            }
        }
    }

    /// The whole tree of `source`, from `old` where unchanged.
    async fn list(
        &self,
        source: &Source,
        old: &Tree,
        early: impl Fn(&Tree),
    ) -> Result<Tree, FetchError> {
        match source {
            Source::Local(dir) => {
                let (dir, old) = (dir.clone(), old.clone());
                tokio::task::spawn_blocking(move || list_local(&dir, &old))
                    .await
                    .map_err(|_| FetchError::Failed)?
            }
            Source::WebDav {
                folder,
                auth,
                preview,
            } => {
                let dav = Dav {
                    http: self.http.clone(),
                    root: folder.clone(),
                    auth: auth.clone(),
                };
                dav.list(old, *preview != Preview::None, early).await
            }
        }
    }

    /// Lists `settings` without touching the current source, for a connection
    /// test: how many photos it holds.
    pub async fn test(
        &self,
        settings: &PhotosSettings,
        limit: Duration,
    ) -> Result<Found, FetchError> {
        let mut source = Source::parse(settings).map_err(|_| FetchError::Invalid)?;
        let seen = Mutex::new(None);
        let count = |tree: &Tree| tree.values().map(|folder| folder.photos.len()).sum();
        let listing = async {
            let early = |tree: &Tree| {
                *seen.lock().unwrap_or_else(|e| e.into_inner()) = Some(count(tree));
            };
            let mut listed = self.list(&source, &Tree::new(), early).await;
            if matches!(listed, Err(FetchError::Unauthorized))
                && let Some(logged_in) = log_in(settings).await?
            {
                source = logged_in;
                listed = self.list(&source, &Tree::new(), early).await;
            }
            listed
        };
        match tokio::time::timeout(limit, listing).await {
            Ok(tree) => Ok(Found {
                photos: count(&tree?),
                partial: false,
            }),
            Err(_) => match *seen.lock().unwrap_or_else(|e| e.into_inner()) {
                Some(photos) => Ok(Found {
                    photos,
                    partial: true,
                }),
                None => Err(FetchError::Timeout),
            },
        }
    }

    /// The names of the folders directly in a WebDAV folder, by name.
    pub async fn subfolders(&self, settings: &PhotosSettings) -> Result<Vec<String>, FetchError> {
        let Ok(Source::WebDav { folder, auth, .. }) = Source::parse(settings) else {
            return Err(FetchError::Invalid);
        };
        let dav = Dav {
            http: self.http.clone(),
            root: folder.clone(),
            auth,
        };
        let listed = tokio::time::timeout(TEST_TIMEOUT, dav.folder(&folder, "", None))
            .await
            .map_err(|_| FetchError::Timeout)??;
        let mut names: Vec<String> = listed.subfolders.into_iter().map(|sub| sub.path).collect();
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    }

    /// The newest photo of the info board that isn't hidden.
    pub fn newest(&self) -> Option<PhotoInfo> {
        let state = self.lock();
        state
            .visible()
            .find(|photo| photo.on_board())
            .map(Photo::info)
    }

    /// The newest photos of the info board that aren't hidden, newest first.
    pub fn recent(&self) -> Vec<PhotoInfo> {
        self.lock()
            .visible()
            .filter(|photo| photo.on_board())
            .take(RECENT)
            .map(Photo::info)
            .collect()
    }

    /// A page of the photos to link as Kürfotos, in any of `folders` or below
    /// (all without), after the cursor of the page before: not hidden, and no
    /// GIFs.
    pub fn page(&self, folders: &[String], after: Option<&Cursor>) -> PhotoPage {
        let state = self.lock();
        let after = after.map(|cursor| (cursor.modified, cursor.id.as_str()));
        let mut matching = state.visible().filter(|photo| {
            after.is_none_or(|after| photo.key() < after)
                && photo.linkable()
                && in_folders(&photo.folder, folders)
        });
        let photos: Vec<_> = matching.by_ref().take(PAGE).collect();
        let next = matching.next().and(photos.last()).map(|last| {
            Cursor {
                modified: last.modified.unix_timestamp_nanos(),
                id: last.id.clone(),
            }
            .to_string()
        });
        PhotoPage {
            photos: photos.into_iter().map(Photo::info).collect(),
            next,
        }
    }

    /// The folders of the source, each with its count of photos to link.
    pub fn folders(&self) -> PhotoFolders {
        let state = self.lock();
        let mut counts: BTreeMap<&str, usize> =
            state.tree.keys().map(|path| (path.as_str(), 0)).collect();
        let mut revision = DefaultHasher::new();
        for photo in state.visible().filter(|photo| photo.linkable()) {
            photo.id.hash(&mut revision);
            let folder = photo.folder.as_str();
            let above = folder.match_indices('/').map(|(at, _)| &folder[..at]);
            for path in above.chain((!folder.is_empty()).then_some(folder)) {
                *counts.entry(path).or_default() += 1;
            }
            *counts.entry("").or_default() += 1;
        }
        PhotoFolders {
            revision: format!("{:016x}", revision.finish()),
            folders: counts
                .into_iter()
                .map(|(path, photos)| PhotoFolder {
                    path: path.to_owned(),
                    photos,
                })
                .collect(),
        }
    }

    /// Why the last listing failed, if it did.
    pub fn error(&self) -> Option<String> {
        self.lock().error.clone()
    }

    /// Hides a photo from the info board, or shows it again, and keeps that
    /// in `db`. False for an unknown photo.
    pub async fn set_hidden(
        &self,
        db: &sqlx::SqlitePool,
        id: &str,
        hidden: bool,
    ) -> Result<bool, sqlx::Error> {
        let (location, source) = {
            let state = self.lock();
            match (
                state.photos.iter().find(|photo| photo.id == id),
                &state.settings,
            ) {
                (Some(photo), Some(settings)) => (photo.location.clone(), settings.source.clone()),
                _ => return Ok(false),
            }
        };
        if hidden {
            sqlx::query("INSERT OR IGNORE INTO hidden_photos (source, location) VALUES (?, ?)")
                .bind(&source)
                .bind(&location)
                .execute(db)
                .await?;
        } else {
            // Its source may be written differently (see `source_key`).
            sqlx::query("DELETE FROM hidden_photos WHERE location = ?")
                .bind(&location)
                .execute(db)
                .await?;
        }
        let mut state = self.lock();
        if state.settings.as_ref().map(|s| &s.source) == Some(&source) {
            if hidden {
                state.hidden.insert(location);
            } else {
                state.hidden.remove(&location);
            }
        }
        Ok(true)
    }

    /// Where the listed photo `id` is, as a Kürfoto stores it: the location
    /// (WebDAV href or local path), which unlike the id doesn't change with
    /// the file, and the photo source it is in.
    pub fn location_of(&self, id: &str) -> Option<(String, String)> {
        let state = self.lock();
        let photo = state.photos.iter().find(|photo| photo.id == id)?;
        Some((
            photo.location.clone(),
            state.settings.as_ref()?.source.clone(),
        ))
    }

    /// The file at `location` of the photo source `photo_source`, as it is
    /// (not scaled by Nextcloud's preview), at most [`kuerfotos::MAX_BYTES`].
    /// The error is for people.
    pub async fn read_original(
        &self,
        location: &str,
        photo_source: &str,
    ) -> Result<Vec<u8>, String> {
        let source = {
            let state = self.lock();
            if state.settings.as_ref().map(|s| source_key(&s.source))
                != Some(source_key(photo_source))
            {
                return Err("Das Foto ist aus einer anderen Fotoquelle.".to_owned());
            }
            state.source.clone().ok_or("Die Fotoquelle ist ungültig.")?
        };
        let unreadable = || "Das Foto ist in der Fotoquelle nicht erreichbar.".to_owned();
        let too_large = || "Die Datei ist größer als 25 MB.".to_owned();
        match source {
            Source::Local(dir) => {
                let path = PathBuf::from(location);
                if !path.starts_with(&dir) {
                    return Err(unreadable());
                }
                let metadata = tokio::fs::metadata(&path).await.map_err(|_| unreadable())?;
                if !metadata.is_file() {
                    return Err(unreadable());
                }
                if metadata.len() > kuerfotos::MAX_BYTES as u64 {
                    return Err(too_large());
                }
                tokio::fs::read(&path).await.map_err(|_| unreadable())
            }
            Source::WebDav { folder, auth, .. } => {
                let url = folder.join(location).map_err(|_| unreadable())?;
                // An href is a path on the server; never follow one to
                // another host with the login.
                if url.origin() != folder.origin() {
                    return Err(unreadable());
                }
                let response = Auth::apply(auth.as_ref(), self.http.get(url))
                    .send()
                    .await
                    .and_then(reqwest::Response::error_for_status)
                    .map_err(|e| {
                        warn!("Couldn't read {location}: {}", e.without_url());
                        unreadable()
                    })?;
                read_limited(response, kuerfotos::MAX_BYTES)
                    .await
                    .map_err(|e| match e {
                        FetchError::TooLarge => too_large(),
                        _ => unreadable(),
                    })
            }
        }
    }

    /// A photo's image, unless it's unknown or hidden.
    pub async fn image(&self, id: &str) -> Result<Option<Image>, String> {
        let (photo, source, generation) = {
            let state = self.lock();
            let Some((photo, source)) = state.visible_photo(id) else {
                return Ok(None);
            };
            if let Some((_, image)) = state.images.iter().find(|(cached, _)| cached == id) {
                return Ok(Some(image.clone()));
            }
            (photo.clone(), source.clone(), state.generation)
        };
        let image = self.fetch(&source, &photo, PREVIEW_SIZE).await?;
        let mut state = self.lock();
        if state.generation != generation {
            return Ok(Some(image));
        }
        state.images.push_front((photo.id, image.clone()));
        state.images.truncate(CACHED_IMAGES);
        Ok(Some(image))
    }

    /// A photo's thumbnail, unless it's unknown or hidden. Not kept: the
    /// picker's many would push the info board's images out.
    pub async fn thumbnail(&self, id: &str) -> Result<Option<Image>, String> {
        let found = self
            .lock()
            .visible_photo(id)
            .map(|(photo, source)| (photo.clone(), source.clone()));
        let Some((photo, source)) = found else {
            return Ok(None);
        };
        let image = self
            .fetch(&source, &photo, kuerfotos::THUMBNAIL_EDGE)
            .await?;
        // Also scales what Nextcloud didn't, e.g. a local file.
        let small = kuerfotos::thumbnail(image.bytes.into()).await?;
        Ok(Some(Image {
            bytes: small.into(),
            content_type: image.content_type,
        }))
    }

    /// The photo, scaled to about `size` where Nextcloud can do it.
    async fn fetch(&self, source: &Source, photo: &Photo, size: u32) -> Result<Image, String> {
        let Source::WebDav {
            folder,
            auth,
            preview,
        } = source
        else {
            let bytes = tokio::fs::read(&photo.location)
                .await
                .map_err(|e| format!("{}: {e}", photo.location))?;
            return Ok(Image {
                bytes: bytes.into(),
                content_type: photo.content_type.clone(),
            });
        };
        if let Some((url, auth)) = preview_url(preview, folder, auth.as_ref(), photo, size) {
            match self.get(url, auth).await {
                Ok(image) if image.content_type.starts_with("image/") => return Ok(image),
                Ok(_) => warn!("Nextcloud's preview of {} is no image", photo.location),
                Err(e) => warn!("No preview of {}: {e}", photo.location),
            }
        }
        let url = folder.join(&photo.location).map_err(|e| e.to_string())?;
        let mut image = self.get(url, auth.as_ref()).await?;
        if !image.content_type.starts_with("image/") {
            image.content_type = photo.content_type.clone();
        }
        Ok(image)
    }

    async fn get(&self, url: Url, auth: Option<&Auth>) -> Result<Image, String> {
        let response = Auth::apply(auth, self.http.get(url.clone()))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("{url}: {e}"))?;
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = response.bytes().await.map_err(|e| format!("{url}: {e}"))?;
        Ok(Image {
            bytes,
            content_type,
        })
    }
}

/// The source of a password protected share after its web login; `None` for any
/// other source.
async fn log_in(settings: &PhotosSettings) -> Result<Option<Source>, FetchError> {
    let Ok(Source::WebDav {
        preview: Preview::Share { base, token },
        ..
    }) = Source::parse(settings)
    else {
        return Ok(None);
    };
    let Some(password) = settings.password.as_deref().filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    let join = |path: String| base.join(&path).map_err(|_| FetchError::Failed);
    let page = join(format!("index.php/s/{token}"))?;
    let cookie = Fetcher::new(IpPolicy::Any)?
        .session(page.as_str(), password)
        .await?;
    // A session opens only this endpoint.
    let folder = join(format!("public.php/dav/files/{token}/"))?;
    Ok(Some(Source::WebDav {
        folder,
        auth: Some(Auth::Session(cookie)),
        preview: Preview::Share { base, token },
    }))
}

/// Lists a WebDAV folder tree; see the module docs.
#[derive(Clone)]
struct Dav {
    http: reqwest::Client,
    root: Url,
    auth: Option<Auth>,
}

impl Dav {
    /// The tree, from `old` where unchanged. Only a failing root is an error;
    /// another folder keeps its last listing, and with its old ETag is tried
    /// again. `early` gets the tree once the root and its subfolders are in.
    async fn list(
        &self,
        old: &Tree,
        trust_etags: bool,
        early: impl Fn(&Tree),
    ) -> Result<Tree, FetchError> {
        let root = self.folder(&self.root, "", None).await?;
        let mut level = root.subfolders.clone();
        let mut tree = Tree::from([(String::new(), Arc::new(root))]);
        early(&tree);
        let mut depth = 1;
        while !level.is_empty() {
            let room = MAX_FOLDERS.saturating_sub(tree.len());
            if level.len() > room {
                warn!("More than {MAX_FOLDERS} photo folders; the deepest are left out");
                // The same ones with every poll.
                level.sort_by(|a, b| a.path.cmp(&b.path));
                level.truncate(room);
            }
            let mut next = vec![];
            for chunk in level.chunks(PARALLEL_LISTINGS) {
                let mut listings = JoinSet::new();
                for sub in chunk {
                    let cached = old.get(&sub.path);
                    if let Some(cached) = cached
                        && unchanged(cached, sub.etag.as_deref(), trust_etags)
                    {
                        next.extend(cached.subfolders.iter().cloned());
                        tree.insert(sub.path.clone(), cached.clone());
                        continue;
                    }
                    let (dav, sub, cached) = (self.clone(), sub.clone(), cached.cloned());
                    listings.spawn(async move {
                        let listed = match Url::parse(&sub.location) {
                            Ok(url) => dav.folder(&url, &sub.path, sub.etag.clone()).await,
                            Err(_) => Err(FetchError::Failed),
                        };
                        let folder = listed.map(Arc::new).unwrap_or_else(|e| {
                            warn!("Couldn't list the photos in {}: {e}", sub.path);
                            cached.unwrap_or_default()
                        });
                        (sub.path, folder)
                    });
                }
                for (path, folder) in listings.join_all().await {
                    next.extend(folder.subfolders.iter().cloned());
                    tree.insert(path, folder);
                }
            }
            if depth == 1 {
                early(&tree);
            }
            depth += 1;
            level = next;
        }
        Ok(tree)
    }

    /// Lists one folder. Only direct children of it count: a server's answer
    /// can't send the listing elsewhere or in circles.
    async fn folder(
        &self,
        url: &Url,
        path: &str,
        etag: Option<String>,
    ) -> Result<Folder, FetchError> {
        let decoded = |path: &str| percent_decode_str(path).decode_utf8_lossy().into_owned();
        let own = decoded(url.path());
        let own = own.trim_end_matches('/');
        let mut folder = Folder {
            etag,
            ..Folder::default()
        };
        for entry in self.propfind(url).await? {
            let Ok(child) = url.join(&entry.href) else {
                continue;
            };
            let child_decoded = decoded(child.path());
            let Some(name) = child_decoded
                .strip_prefix(own)
                .and_then(|rest| rest.strip_prefix('/'))
                .map(|rest| rest.trim_end_matches('/'))
                .filter(|name| !name.is_empty() && !name.contains('/'))
                .filter(|_| child.origin() == self.root.origin())
            else {
                continue;
            };
            if entry.collection {
                folder.subfolders.push(Subfolder {
                    path: child_path(path, name),
                    location: child.into(),
                    etag: entry.etag,
                });
            } else if let Some(photo) = entry.photo(path) {
                folder.photos.push(Arc::new(photo));
            }
        }
        Ok(folder)
    }

    async fn propfind(&self, url: &Url) -> Result<Vec<DavEntry>, FetchError> {
        let request = self
            .http
            .request(
                Method::from_bytes(b"PROPFIND").expect("valid method"),
                url.clone(),
            )
            .header("Depth", "1")
            .header(
                CONTENT_TYPE,
                HeaderValue::from_static("application/xml; charset=utf-8"),
            )
            .body(PROPFIND_BODY);
        // Behind a share's session, the path holds the share's token.
        let logged = match self.auth {
            Some(Auth::Session(_)) => "A share folder",
            _ => url.as_str(),
        };
        let failed = |e: reqwest::Error| {
            let e = e.without_url();
            warn!("{logged}: {e}");
            FetchError::from(e)
        };
        let response = Auth::apply(self.auth.as_ref(), request)
            .send()
            .await
            .map_err(failed)?;
        match response.status() {
            status if status.is_success() => {}
            StatusCode::UNAUTHORIZED => return Err(FetchError::Unauthorized),
            status => return Err(FetchError::Status(status.as_u16())),
        }
        let xml = response.text().await.map_err(failed)?;
        parse_multistatus(&xml).map_err(|e| {
            warn!("{logged}: {e}");
            FetchError::NotWebDav
        })
    }
}

/// The preview URL of a photo from Nextcloud, with the login it needs.
fn preview_url<'a>(
    preview: &Preview,
    folder: &Url,
    auth: Option<&'a Auth>,
    photo: &Photo,
    size: u32,
) -> Option<(Url, Option<&'a Auth>)> {
    let size = size.to_string();
    match preview {
        Preview::Account { base } => {
            let mut url = base.join("index.php/core/preview").ok()?;
            url.query_pairs_mut()
                .append_pair("fileId", photo.file_id.as_deref()?)
                .append_pair("x", &size)
                .append_pair("y", &size)
                .append_pair("a", "1");
            Some((url, auth))
        }
        Preview::Share { base, token } => {
            // The path inside the share, e.g. "/Freitag/IMG_1.jpg".
            let root = folder.path().trim_end_matches('/');
            let inside = photo.location.strip_prefix(root)?;
            let inside = percent_decode_str(inside).decode_utf8().ok()?;
            let mut url = base
                .join(&format!(
                    "index.php/apps/files_sharing/publicpreview/{token}"
                ))
                .ok()?;
            url.query_pairs_mut()
                .append_pair("file", &inside)
                .append_pair("x", &size)
                .append_pair("y", &size)
                .append_pair("a", "1");
            // Previews of a share need no password, but a protected one's session.
            Some((url, auth.filter(|auth| matches!(auth, Auth::Session(_)))))
        }
        Preview::None => None,
    }
}

/// The image types browsers show; others (e.g. HEIC, raw) are left out.
fn image_type(name: &str) -> Option<&'static str> {
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

/// The images of a local folder tree. A subfolder that can't be read keeps
/// its listing from `old`.
fn list_local(root: &Path, old: &Tree) -> Result<Tree, FetchError> {
    let mut tree = Tree::new();
    let mut queue = VecDeque::from([Subfolder {
        path: String::new(),
        location: root.to_string_lossy().into_owned(),
        etag: None,
    }]);
    while let Some(sub) = queue.pop_front() {
        if tree.len() == MAX_FOLDERS {
            warn!("More than {MAX_FOLDERS} photo folders; the deepest are left out");
            break;
        }
        let dir = if sub.path.is_empty() {
            root.to_path_buf()
        } else {
            PathBuf::from(&sub.location)
        };
        let folder = match local_folder(&dir, &sub.path) {
            Ok(folder) => Arc::new(folder),
            Err(e) if sub.path.is_empty() => {
                warn!("{}: {e}", dir.display());
                return Err(FetchError::NoFolder);
            }
            Err(e) => {
                warn!("Couldn't list the photos in {}: {e}", dir.display());
                old.get(&sub.path).cloned().unwrap_or_default()
            }
        };
        queue.extend(folder.subfolders.iter().cloned());
        tree.insert(sub.path, folder);
    }
    Ok(tree)
}

fn local_folder(dir: &Path, path: &str) -> std::io::Result<Folder> {
    let mut folder = Folder::default();
    for entry in std::fs::read_dir(dir)?.flatten() {
        // Doesn't follow symlinks, so links can't lead in circles.
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let location = entry.path().to_string_lossy().into_owned();
        let name = entry.file_name().to_string_lossy().into_owned();
        if metadata.is_dir() {
            folder.subfolders.push(Subfolder {
                path: child_path(path, &name),
                location,
                etag: None,
            });
            continue;
        }
        let (Some(content_type), Ok(modified)) = (image_type(&name), metadata.modified()) else {
            continue;
        };
        folder.photos.push(Arc::new(Photo::new(
            path.to_owned(),
            location,
            modified.into(),
            content_type.to_owned(),
            None,
        )));
    }
    // `read_dir` has no order, and an unchanged folder should compare equal.
    folder.photos.sort_by(|a, b| a.location.cmp(&b.location));
    folder.subfolders.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(folder)
}

/// An entry of a WebDAV `PROPFIND` answer.
#[derive(Debug, PartialEq)]
struct DavEntry {
    href: String,
    modified: Option<OffsetDateTime>,
    content_type: Option<String>,
    collection: bool,
    etag: Option<String>,
    file_id: Option<String>,
}

impl DavEntry {
    fn photo(self, folder: &str) -> Option<Photo> {
        let decoded = percent_decode_str(&self.href)
            .decode_utf8_lossy()
            .into_owned();
        let content_type = self
            .content_type
            .filter(|t| {
                matches!(
                    t.as_str(),
                    "image/jpeg" | "image/png" | "image/webp" | "image/gif"
                )
            })
            .or_else(|| image_type(&decoded).map(str::to_owned))?;
        Some(Photo::new(
            folder.to_owned(),
            self.href,
            self.modified?,
            content_type,
            self.file_id,
        ))
    }
}

fn parse_multistatus(xml: &str) -> Result<Vec<DavEntry>, String> {
    const DAV: &str = "DAV:";
    const OWNCLOUD: &str = "http://owncloud.org/ns";
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Invalid WebDAV answer: {e}"))?;
    if !doc.root_element().has_tag_name((DAV, "multistatus")) {
        return Err("No WebDAV answer".to_owned());
    }
    let text = |node: roxmltree::Node, name: (&str, &str)| {
        node.descendants()
            .find(|n| n.has_tag_name(name))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    Ok(doc
        .descendants()
        .filter(|n| n.has_tag_name((DAV, "response")))
        .filter_map(|response| {
            Some(DavEntry {
                href: text(response, (DAV, "href"))?,
                modified: text(response, (DAV, "getlastmodified")).and_then(|date| {
                    OffsetDateTime::parse(&date.replace(" GMT", " +0000"), &Rfc2822).ok()
                }),
                content_type: text(response, (DAV, "getcontenttype"))
                    .map(|t| t.split(';').next().unwrap_or_default().trim().to_owned()),
                collection: response
                    .descendants()
                    .any(|n| n.has_tag_name((DAV, "collection"))),
                etag: text(response, (DAV, "getetag")),
                file_id: text(response, (OWNCLOUD, "fileid")),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(source: &str, user: Option<&str>, password: Option<&str>) -> PhotosSettings {
        PhotosSettings {
            source: source.into(),
            user: user.map(Into::into),
            password: password.map(Into::into),
        }
    }

    fn url(url: &str) -> Url {
        Url::parse(url).unwrap()
    }

    #[test]
    fn a_new_source_starts_over() {
        let photos = Photos::new().unwrap();
        assert!(!photos.configured());
        assert!(photos.configure(Some(&settings("/srv/fotos", None, None))));
        assert!(!photos.configure(Some(&settings("/srv/fotos", None, None))));
        assert!(photos.configured());
        photos.lock().photos.push(Arc::new(Photo::new(
            String::new(),
            "/srv/fotos/a.jpg".into(),
            OffsetDateTime::UNIX_EPOCH,
            "image/jpeg".into(),
            None,
        )));
        assert!(photos.newest().is_some());

        assert!(photos.configure(Some(&settings("/srv/andere", None, None))));
        assert_eq!(photos.newest(), None);

        assert!(photos.configure(Some(&settings(" ", None, None))));
        assert!(!photos.configured());
        assert!(photos.error().unwrap().contains("empty"));
        assert!(photos.configure(None));
        assert_eq!(photos.error(), None);
    }

    #[test]
    fn sources_are_recognized() {
        assert_eq!(
            Source::parse(&settings("/srv/fotos", None, None)),
            Ok(Source::Local("/srv/fotos".into()))
        );
        assert_eq!(
            Source::parse(&settings(
                "https://cloud.example.org/remote.php/dav/files/anna/Fotos",
                Some("anna"),
                Some("app-password")
            )),
            Ok(Source::WebDav {
                folder: url("https://cloud.example.org/remote.php/dav/files/anna/Fotos/"),
                auth: Some(Auth::Basic("anna".into(), "app-password".into())),
                preview: Preview::Account {
                    base: url("https://cloud.example.org/")
                },
            })
        );
        // A share link, also of a Nextcloud in a subfolder.
        assert_eq!(
            Source::parse(&settings(
                "https://example.org/cloud/index.php/s/AbC123",
                None,
                None
            )),
            Ok(Source::WebDav {
                folder: url("https://example.org/cloud/public.php/webdav/"),
                auth: Some(Auth::Basic("AbC123".into(), String::new())),
                preview: Preview::Share {
                    base: url("https://example.org/cloud/"),
                    token: "AbC123".into()
                },
            })
        );
        assert_eq!(
            Source::parse(&settings(
                "https://cloud.example.org/s/AbC123/",
                None,
                Some("geheim")
            )),
            Ok(Source::WebDav {
                folder: url("https://cloud.example.org/public.php/webdav/"),
                auth: Some(Auth::Basic("AbC123".into(), "geheim".into())),
                preview: Preview::Share {
                    base: url("https://cloud.example.org/"),
                    token: "AbC123".into()
                },
            })
        );
    }

    #[test]
    fn a_propfind_answer_is_read() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
  <d:response>
    <d:href>/remote.php/dav/files/anna/Fotos/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/remote.php/dav/files/anna/Fotos/Kür%201.JPG</d:href>
    <d:propstat>
      <d:prop>
        <d:getlastmodified>Tue, 13 Oct 2026 10:00:00 GMT</d:getlastmodified>
        <d:getcontenttype>image/jpeg</d:getcontenttype>
        <d:resourcetype/>
        <oc:fileid>42</oc:fileid>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;
        let entries = parse_multistatus(xml).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].collection);
        let photo = entries.into_iter().nth(1).unwrap().photo("").unwrap();
        assert_eq!(
            photo.location,
            "/remote.php/dav/files/anna/Fotos/Kür%201.JPG"
        );
        assert_eq!(photo.content_type, "image/jpeg");
        assert_eq!(photo.file_id.as_deref(), Some("42"));
        assert_eq!(photo.modified.unix_timestamp(), 1_791_885_600);
    }

    #[test]
    fn a_chosen_folder_includes_what_is_below_it() {
        let chosen = |folders: &[&str]| folders.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        assert!(in_folders("Freitag/tief", &[]));
        assert!(in_folders("Freitag", &chosen(&["Freitag"])));
        assert!(in_folders("Freitag/tief", &chosen(&["Samstag", "Freitag"])));
        assert!(!in_folders("Freitag", &chosen(&["Frei"])));
        assert!(!in_folders("", &chosen(&["Freitag"])));
        assert!(!in_folders("Freitag", &chosen(&["Freitag/tief"])));
    }

    #[test]
    fn a_folder_is_only_reused_with_the_same_trusted_etag() {
        let folder = |etag: Option<&str>| Folder {
            etag: etag.map(Into::into),
            ..Folder::default()
        };
        assert!(unchanged(&folder(Some("a")), Some("a"), true));
        assert!(!unchanged(&folder(Some("a")), Some("b"), true));
        assert!(!unchanged(&folder(None), None, true));
        assert!(!unchanged(&folder(Some("a")), None, true));
        // Failed before: nothing to reuse.
        assert!(!unchanged(&folder(None), Some("a"), true));
        assert!(!unchanged(&folder(Some("a")), Some("a"), false));
    }

    #[test]
    fn a_cursor_survives_the_round_trip() {
        let cursor = Cursor {
            modified: -5,
            id: "00ff".into(),
        };
        assert_eq!(cursor.to_string().parse(), Ok(cursor));
        assert!("abc".parse::<Cursor>().is_err());
        assert!("x.00ff".parse::<Cursor>().is_err());
    }

    #[test]
    fn previews_come_from_nextcloud() {
        let photo = Photo::new(
            "Freitag".into(),
            "/cloud/public.php/webdav/Freitag/Kür%201.jpg".into(),
            OffsetDateTime::UNIX_EPOCH,
            "image/jpeg".into(),
            Some("42".into()),
        );
        let share = Preview::Share {
            base: url("https://example.org/cloud/"),
            token: "AbC123".into(),
        };
        let folder = url("https://example.org/cloud/public.php/webdav/");
        let (preview, auth) = preview_url(&share, &folder, None, &photo, PREVIEW_SIZE).unwrap();
        assert_eq!(
            preview.as_str(),
            "https://example.org/cloud/index.php/apps/files_sharing/publicpreview/AbC123?file=%2FFreitag%2FK%C3%BCr+1.jpg&x=1920&y=1920&a=1"
        );
        assert_eq!(auth, None);

        let login = Auth::Basic("anna".to_owned(), "app-password".to_owned());
        let account = Preview::Account {
            base: url("https://cloud.example.org/"),
        };
        let (preview, auth) =
            preview_url(&account, &folder, Some(&login), &photo, PREVIEW_SIZE).unwrap();
        assert_eq!(
            preview.as_str(),
            "https://cloud.example.org/index.php/core/preview?fileId=42&x=1920&y=1920&a=1"
        );
        assert_eq!(auth, Some(&login));
    }
}
