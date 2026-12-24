//! Downloads the videos of the video qualification applications (#414,
//! ADR 0035): a background worker takes queued applications, fetches each
//! from its public link, Nextcloud share or authenticated WebDAV URL and
//! keeps the copy privately in the data folder `video_downloads`.
//!
//! The URL comes from a club, so the fetcher trusts nothing: every hop of a
//! redirect chain is validated, addresses are checked after DNS resolution,
//! credentials never leave their own origin, and errors never carry a URL
//! (share tokens are secrets).

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use reqwest::{
    Method, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{
        CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HeaderMap, HeaderName, HeaderValue, LOCATION,
        SET_COOKIE, USER_AGENT,
    },
    redirect,
};
use time::OffsetDateTime;
use tokio::{io::AsyncWriteExt, sync::Notify};
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    reloadable_sqlite::ReloadableSqlite,
    system_settings,
    video_applications::{UrlMatch, instance_key, match_video_url, share_file_path},
};

/// Data folder of the downloaded videos (ADR 0026). Served only through an
/// authenticated endpoint.
pub const DOWNLOADS_DIR: &str = "video_downloads";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// No data for this long aborts a transfer.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// A whole download, however slow.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const MAX_REDIRECTS: usize = 5;
/// A folder listing for a connection test, however slow.
const LIST_TIMEOUT: Duration = Duration::from_secs(20);
/// The most of a listing's answer that is read.
const LIST_MAX_BYTES: usize = 1 << 20;
/// The most of a share's login page that is read.
const LOGIN_PAGE_MAX_BYTES: usize = 1 << 20;
/// The worker also looks at the queue this often: a change made on another
/// instance sharing the database wakes only that one.
const POLL: Duration = Duration::from_secs(300);

/// A Nextcloud WebDAV profile (ADR 0030) as the download needs it.
#[derive(Clone)]
pub struct Profile {
    pub instance_url: String,
    pub username: String,
    pub app_password: String,
}

/// A configured public share root; `mapped` is its profile and the folder of
/// that account the share maps to (for shares that disallow downloads).
#[derive(Clone)]
pub struct ShareRoot {
    pub instance_url: String,
    pub token: String,
    pub password: Option<String>,
    pub mapped: Option<(Profile, String)>,
}

/// HTTP basic credentials; never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Credentials(***)")
    }
}

/// How to fetch a submitted video URL. Credentials are only for `url`'s own
/// origin; the fetcher drops them on a redirect to another origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadPlan {
    pub url: String,
    pub credentials: Option<Credentials>,
    /// The password is the club's: a 401 then means `needs_password`.
    pub club_password: bool,
    /// Set for a Nextcloud public share (`public.php`): Nextcloud answers it
    /// only with `X-Requested-With: XMLHttpRequest`, password or not.
    pub share: Option<PublicShare>,
}

/// A public share's web login. Some Nextcloud servers refuse basic auth on
/// `public.php` even with the right password, so a share that asks is logged
/// in to as a browser would (#588).
#[derive(Clone, PartialEq, Eq)]
pub struct PublicShare {
    /// The share's page, `<instance>/index.php/s/<token>`, which a Nextcloud
    /// serves with and without URL rewriting.
    pub page: String,
    pub password: Option<String>,
}

impl std::fmt::Debug for PublicShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PublicShare(***)")
    }
}

const UNSUPPORTED: &str = "Die URL wird nicht unterstützt.";

/// A folder's WebDAV URL ends with a slash.
fn folder_url(mut url: String) -> String {
    if !url.ends_with('/') {
        url.push('/');
    }
    url
}

/// The URL below `base` (an instance URL) with `segments` appended, encoded.
/// `None` if a segment is `..`: a path must stay inside its share or folder.
fn join_segments(base: &str, segments: &[&str]) -> Option<String> {
    let mut url = url::Url::parse(base).ok()?;
    let mut parts = vec![];
    for segment in segments.iter().flat_map(|s| s.split('/')) {
        match segment {
            "" | "." => {}
            ".." => return None,
            s => parts.push(s),
        }
    }
    url.path_segments_mut().ok()?.pop_if_empty().extend(parts);
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

/// Decides how a submitted video URL is fetched (ADR 0035), matching it as
/// [`match_video_url`] does: a profile's WebDAV URL with the profile's
/// credentials, a share of a configured root with the root's password
/// (through the mapped account folder when it has one), any other Nextcloud
/// share with the club's password for this act only, and every other link as
/// it is.  if the URL can't be fetched.
pub fn plan_download(
    video_url: &str,
    profiles: &[Profile],
    roots: &[ShareRoot],
    club_password: Option<&str>,
) -> Result<DownloadPlan, &'static str> {
    let url = url::Url::parse(video_url.trim()).map_err(|_| UNSUPPORTED)?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(UNSUPPORTED);
    }
    let matched = match_video_url(
        video_url,
        profiles.iter().map(|p| p.instance_url.as_str()),
        roots
            .iter()
            .map(|r| (r.instance_url.as_str(), r.token.as_str())),
    );
    let (instance, token, root) = match matched {
        UrlMatch::Profile(profile) => {
            return Ok(DownloadPlan {
                url: url.to_string(),
                credentials: Some(profiles[profile].credentials()),
                club_password: false,
                share: None,
            });
        }
        UrlMatch::Other => {
            return Ok(DownloadPlan {
                url: url.to_string(),
                credentials: None,
                club_password: false,
                share: None,
            });
        }
        UrlMatch::ShareRoot {
            root,
            instance,
            token,
        } => (instance, token, Some(&roots[root])),
        UrlMatch::UnmatchedShare { instance, token } => (instance, token, None),
    };
    let file = share_file_path(&url);
    let file: Vec<&str> = file.iter().map(String::as_str).collect();
    if let Some((profile, folder)) = root.and_then(|r| r.mapped.as_ref()) {
        let base = instance_key(&profile.instance_url).ok_or(UNSUPPORTED)?;
        let mut segments = vec![
            "remote.php",
            "dav",
            "files",
            profile.username.as_str(),
            folder,
        ];
        segments.extend(&file);
        return Ok(DownloadPlan {
            url: join_segments(&base, &segments).ok_or(UNSUPPORTED)?,
            credentials: Some(profile.credentials()),
            club_password: false,
            share: None,
        });
    }
    // Nextcloud 29+: a share's files are at /public.php/dav/files/<token>.
    let mut segments = vec!["public.php", "dav", "files", token.as_str()];
    segments.extend(&file);
    let (password, club) = match root {
        Some(root) => (root.password.clone(), false),
        None => (club_password.map(str::to_string), true),
    };
    Ok(DownloadPlan {
        url: join_segments(&instance, &segments).ok_or(UNSUPPORTED)?,
        credentials: None,
        club_password: club,
        share: Some(PublicShare {
            page: join_segments(&instance, &["index.php", "s", &token]).ok_or(UNSUPPORTED)?,
            password,
        }),
    })
}

impl ShareRoot {
    /// The plan to list the share's top level (or the mapped folder), planned
    /// as a download of the share's own link is.
    pub fn listing_plan(&self) -> Result<DownloadPlan, &'static str> {
        let link = format!("{}/s/{}", self.instance_url, self.token);
        let mut plan = plan_download(&link, &[], std::slice::from_ref(self), None)?;
        plan.url = folder_url(plan.url);
        Ok(plan)
    }
}

impl Profile {
    /// The WebDAV URL of `folder` (empty: the root) in the profile's account.
    pub fn folder_url(&self, folder: &str) -> Option<String> {
        let base = instance_key(&self.instance_url)?;
        let segments = ["remote.php", "dav", "files", self.username.as_str(), folder];
        join_segments(&base, &segments).map(folder_url)
    }

    /// The plan to list the top level of the profile's user folder.
    pub fn listing_plan(&self) -> Result<DownloadPlan, &'static str> {
        Ok(DownloadPlan {
            url: self.folder_url("").ok_or(UNSUPPORTED)?,
            credentials: Some(self.credentials()),
            club_password: false,
            share: None,
        })
    }

    fn credentials(&self) -> Credentials {
        Credentials {
            username: self.username.clone(),
            password: self.app_password.clone(),
        }
    }
}

/// Which addresses the fetcher may connect to. Downloads are `Strict`;
/// `AllowLoopback` exists for tests with a local server and still blocks
/// private, link-local and metadata addresses. `Any` is only for the photo
/// source an organizer sets up, which may be in the hall's network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpPolicy {
    Strict,
    AllowLoopback,
    Any,
}

fn v4_blocked(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || a == 0
        // 100.64.0.0/10 carrier-grade NAT, 192.0.0.0/24, 198.18.0.0/15, 240.0.0.0/4
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 240
        // Documentation ranges.
        || (a == 192 && b == 0 && c == 2)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
}

fn v6_blocked(ip: Ipv6Addr, policy: IpPolicy) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_ip(IpAddr::V4(v4), policy);
    }
    let s = ip.segments();
    let embedded = |hi: u16, lo: u16| {
        let [a, b] = hi.to_be_bytes();
        let [c, d] = lo.to_be_bytes();
        IpAddr::V4(Ipv4Addr::new(a, b, c, d))
    };
    if ip.is_loopback() {
        return policy != IpPolicy::AllowLoopback;
    }
    ip.is_unspecified()
        || ip.is_multicast()
        // fc00::/7 unique local, fe80::/10 link-local, 2001:db8::/32 documentation
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] == 0x2001 && s[1] == 0xdb8)
        // IPv4-compatible (::/96), NAT64 (64:ff9b::/96) and 6to4 (2002::/16) embed an IPv4 address.
        || (s[..6] == [0; 6] && is_blocked_ip(embedded(s[6], s[7]), policy))
        || (s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0; 4] && is_blocked_ip(embedded(s[6], s[7]), policy))
        || (s[0] == 0x2002 && is_blocked_ip(embedded(s[1], s[2]), policy))
}

/// Whether the fetcher must not connect to `ip`.
pub fn is_blocked_ip(ip: IpAddr, policy: IpPolicy) -> bool {
    match ip {
        _ if policy == IpPolicy::Any => false,
        IpAddr::V4(v4) if v4.is_loopback() => policy != IpPolicy::AllowLoopback,
        IpAddr::V4(v4) => v4_blocked(v4),
        IpAddr::V6(v6) => v6_blocked(v6, policy),
    }
}

/// Why a download failed. The messages are shown to clubs and admins: they
/// never contain a URL, a token or a password.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    #[error("Die Adresse ist nicht erlaubt (nur öffentliche http(s)-Adressen).")]
    Blocked,
    #[error("Zu viele Weiterleitungen.")]
    TooManyRedirects,
    #[error("Zeitüberschreitung beim Herunterladen.")]
    Timeout,
    #[error("Der Server ist nicht erreichbar.")]
    Unreachable,
    #[error("Der Server verlangt Zugangsdaten, die nicht passen.")]
    Unauthorized,
    #[error("Der Server antwortet mit dem Status {0}.")]
    Status(u16),
    #[error("Der Link führt auf kein Video.")]
    NotAVideo,
    #[error("Das Video ist größer als erlaubt.")]
    TooLarge,
    #[error("Der Speicher für Videos ist voll.")]
    StorageFull,
    #[error("Das Herunterladen ist fehlgeschlagen.")]
    Failed,
    #[error("Die Adresse ist kein WebDAV-Ordner.")]
    NotWebDav,
    #[error("Den Ordner gibt es nicht oder er ist nicht lesbar.")]
    NoFolder,
    #[error("Die Adresse ist ungültig.")]
    Invalid,
}

impl FetchError {
    /// The message for listing a folder, not for downloading a video.
    pub fn connection_message(&self) -> String {
        match self {
            Self::Status(404) => "Nicht gefunden: Link oder Ordner stimmen nicht.".into(),
            Self::Timeout => "Zeitüberschreitung: der Server antwortet nicht.".into(),
            Self::Failed => "Die Verbindung ist fehlgeschlagen.".into(),
            other => other.to_string(),
        }
    }
}

impl From<reqwest::Error> for FetchError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Self::Timeout
        } else if e.is_connect() {
            // The resolver refuses blocked addresses as a connect error.
            Self::Unreachable
        } else {
            Self::Failed
        }
    }
}

/// Checks a URL before it is requested: `http(s)` only, no credentials in
/// it, and a host that is not obviously internal. Names are checked again
/// after resolution by [`GuardedResolver`].
pub fn check_url(url: &url::Url, policy: IpPolicy) -> Result<(), FetchError> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(FetchError::Blocked);
    }
    match url.host() {
        None => Err(FetchError::Blocked),
        Some(url::Host::Ipv4(ip)) => blocked(IpAddr::V4(ip), policy),
        Some(url::Host::Ipv6(ip)) => blocked(IpAddr::V6(ip), policy),
        Some(url::Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_lowercase();
            let internal = name == "localhost"
                || [".localhost", ".local", ".internal"]
                    .iter()
                    .any(|suffix| name.ends_with(suffix));
            if internal && policy == IpPolicy::Strict {
                Err(FetchError::Blocked)
            } else {
                Ok(())
            }
        }
    }
}

fn blocked(ip: IpAddr, policy: IpPolicy) -> Result<(), FetchError> {
    if is_blocked_ip(ip, policy) {
        Err(FetchError::Blocked)
    } else {
        Ok(())
    }
}

/// Resolves names and drops blocked addresses, so a name that points inside
/// (also after a redirect or a DNS change) never gets a connection.
struct GuardedResolver(IpPolicy);

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.0;
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| !is_blocked_ip(address.ip(), policy))
                .collect();
            if addresses.is_empty() {
                return Err("blocked address".into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

/// What a finished transfer left in the file.
#[derive(Debug, PartialEq, Eq)]
pub struct Fetched {
    pub size: u64,
    /// Always a `video/*` type; anything else is refused.
    pub content_type: String,
}

/// A share login's session cookies, by name.
type Cookies = HashMap<String, String>;

/// Fetches single files under the rules above.
pub struct Fetcher {
    http: reqwest::Client,
    policy: IpPolicy,
}

impl Fetcher {
    pub fn new(policy: IpPolicy) -> Result<Self, FetchError> {
        // reqwest uses rustls; the first install wins.
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let mut http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            // Redirects are followed by hand: every hop is validated.
            .redirect(redirect::Policy::none());
        if policy != IpPolicy::Any {
            // A proxy would resolve names itself and bypass the address check.
            http = http
                .no_proxy()
                .dns_resolver(Arc::new(GuardedResolver(policy)));
        }
        let http = http.build().map_err(|_| FetchError::Failed)?;
        Ok(Self { http, policy })
    }

    /// The `Cookie` header of a password protected share's web login.
    pub async fn session(&self, page: &str, password: &str) -> Result<HeaderValue, FetchError> {
        let url = url::Url::parse(page).map_err(|_| FetchError::Blocked)?;
        let mut cookies = Cookies::new();
        self.log_in(page, password, &url.origin(), &mut cookies)
            .await?;
        cookie_header(&cookies)
    }

    /// Streams the plan's URL into `dest`. Aborts when the file exceeds
    /// `max_video` bytes (too large) or `max_total` (storage full; the room
    /// the storage cap has left). Leaves no file behind on an error.
    pub async fn fetch(
        &self,
        plan: &DownloadPlan,
        dest: &Path,
        max_video: u64,
        max_total: u64,
    ) -> Result<Fetched, FetchError> {
        let result = tokio::time::timeout(
            TOTAL_TIMEOUT,
            self.transfer(plan, dest, max_video, max_total),
        )
        .await
        .unwrap_or(Err(FetchError::Timeout));
        if result.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        result
    }

    /// Counts the entries below a folder with a WebDAV `PROPFIND` of depth 1
    /// (the answer lists the folder itself first), for the connection test.
    pub async fn list(&self, plan: &DownloadPlan) -> Result<usize, FetchError> {
        let method = Method::from_bytes(b"PROPFIND").map_err(|_| FetchError::Failed)?;
        let headers = HeaderMap::from_iter([(
            HeaderName::from_static("depth"),
            HeaderValue::from_static("1"),
        )]);
        tokio::time::timeout(LIST_TIMEOUT, async {
            let response = self.open(method, plan, headers).await?;
            match response.status() {
                StatusCode::MULTI_STATUS => {}
                StatusCode::UNAUTHORIZED => return Err(FetchError::Unauthorized),
                status => return Err(FetchError::Status(status.as_u16())),
            }
            let body = read_limited(response, LIST_MAX_BYTES)
                .await
                .map_err(not_a_video_limit)?;
            let responses = String::from_utf8_lossy(&body)
                .matches("<d:response>")
                .count();
            Ok(responses.saturating_sub(1))
        })
        .await
        .unwrap_or(Err(FetchError::Timeout))
    }

    /// The bytes of a public link, without any credentials, at most
    /// `max_bytes`: for Kürfotos.
    pub async fn fetch_bytes(
        &self,
        url: &str,
        max_bytes: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, FetchError> {
        let plan = DownloadPlan {
            url: url.to_owned(),
            credentials: None,
            club_password: false,
            share: None,
        };
        tokio::time::timeout(timeout, async {
            let response = self.open(Method::GET, &plan, HeaderMap::new()).await?;
            match response.status() {
                StatusCode::OK => read_limited(response, max_bytes).await,
                status => Err(FetchError::Status(status.as_u16())),
            }
        })
        .await
        .unwrap_or(Err(FetchError::Timeout))
    }

    /// Sends the plan's request. A share that answers 401 and has a password
    /// is logged in to and asked again; the session lives for this call only.
    async fn open(
        &self,
        method: Method,
        plan: &DownloadPlan,
        headers: HeaderMap,
    ) -> Result<reqwest::Response, FetchError> {
        let url = url::Url::parse(&plan.url).map_err(|_| FetchError::Blocked)?;
        let origin = url.origin();
        let mut cookies = Cookies::new();
        let response = self
            .follow(
                method.clone(),
                url.clone(),
                &origin,
                Some(plan),
                &headers,
                &mut cookies,
            )
            .await?;
        let Some(PublicShare {
            page,
            password: Some(password),
        }) = &plan.share
        else {
            return Ok(response);
        };
        if response.status() != StatusCode::UNAUTHORIZED {
            return Ok(response);
        }
        self.log_in(page, password, &origin, &mut cookies).await?;
        self.follow(method, url, &origin, Some(plan), &headers, &mut cookies)
            .await
    }

    /// The web login of a password protected share: the page gives a request
    /// token, posting it with the password opens the session in `cookies`.
    async fn log_in(
        &self,
        page: &str,
        password: &str,
        origin: &url::Origin,
        cookies: &mut Cookies,
    ) -> Result<(), FetchError> {
        let url = url::Url::parse(page).map_err(|_| FetchError::Blocked)?;
        let response = self
            .follow(Method::GET, url, origin, None, &HeaderMap::new(), cookies)
            .await?;
        if response.status() != StatusCode::OK {
            return Err(FetchError::Status(response.status().as_u16()));
        }
        // Another origin's page: the password stays here.
        if response.url().origin() != *origin {
            return Err(FetchError::Failed);
        }
        let html = read_limited(response, LOGIN_PAGE_MAX_BYTES)
            .await
            .map_err(not_a_video_limit)?;
        let html = String::from_utf8_lossy(&html);
        let (token, _) = html
            .split_once("data-requesttoken=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .ok_or(FetchError::Failed)?;
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("requesttoken", token)
            .append_pair("password", password)
            .finish();
        let action = url::Url::parse(&format!("{page}/authenticate/showShare"))
            .map_err(|_| FetchError::Blocked)?;
        let headers = HeaderMap::from_iter([(
            CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        )]);
        // Sent once and never followed: the password goes to this URL only.
        let response = self
            .send(
                Method::POST,
                &action,
                origin,
                None,
                &headers,
                cookies,
                Some(form),
            )
            .await?;
        match response.status() {
            status if status.is_redirection() => {
                let to = redirect_target(&action, &response)?;
                if to.origin() != *origin {
                    Err(FetchError::Failed)
                } else if to.path() == action.path() {
                    Err(FetchError::Unauthorized)
                } else {
                    Ok(())
                }
            }
            // A wrong password shows the form again.
            StatusCode::OK | StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                Err(FetchError::Unauthorized)
            }
            status => Err(FetchError::Status(status.as_u16())),
        }
    }

    /// Sends the request, following redirects by hand: every hop is checked.
    async fn follow(
        &self,
        method: Method,
        mut url: url::Url,
        origin: &url::Origin,
        plan: Option<&DownloadPlan>,
        headers: &HeaderMap,
        cookies: &mut Cookies,
    ) -> Result<reqwest::Response, FetchError> {
        for _ in 0..=MAX_REDIRECTS {
            let response = self
                .send(method.clone(), &url, origin, plan, headers, cookies, None)
                .await?;
            if !response.status().is_redirection() {
                return Ok(response);
            }
            url = redirect_target(&url, &response)?;
        }
        Err(FetchError::TooManyRedirects)
    }

    /// One request to a checked URL. The session's cookies and the plan's
    /// credentials and headers go only to `origin`.
    #[allow(clippy::too_many_arguments)]
    async fn send(
        &self,
        method: Method,
        url: &url::Url,
        origin: &url::Origin,
        plan: Option<&DownloadPlan>,
        headers: &HeaderMap,
        cookies: &mut Cookies,
        body: Option<String>,
    ) -> Result<reqwest::Response, FetchError> {
        check_url(url, self.policy)?;
        let own = url.origin() == *origin;
        let mut request = self
            .http
            .request(method, url.clone())
            .headers(headers.clone())
            .header(USER_AGENT, "einrad-server");
        if let (Some(plan), true) = (plan, own) {
            if let Some(Credentials { username, password }) = &plan.credentials {
                request = request.basic_auth(username, Some(password));
            }
            if plan.share.is_some() {
                request = request.header("X-Requested-With", "XMLHttpRequest");
            }
        }
        if own && !cookies.is_empty() {
            request = request.header(COOKIE, cookie_header(cookies)?);
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        let response = request
            .send()
            .await
            .map_err(|e| FetchError::from(e.without_url()))?;
        if own {
            for header in response.headers().get_all(SET_COOKIE) {
                let pair = header.to_str().ok().and_then(|h| h.split(';').next());
                if let Some((name, value)) = pair.and_then(|p| p.split_once('=')) {
                    cookies.insert(name.trim().into(), value.trim().into());
                }
            }
        }
        Ok(response)
    }

    async fn transfer(
        &self,
        plan: &DownloadPlan,
        dest: &Path,
        max_video: u64,
        max_total: u64,
    ) -> Result<Fetched, FetchError> {
        let mut response = self.open(Method::GET, plan, HeaderMap::new()).await?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => return Err(FetchError::Unauthorized),
            status => return Err(FetchError::Status(status.as_u16())),
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(';').next().unwrap_or("").trim().to_lowercase());
        // Only videos: a club's URL must not read other files of an account back.
        let content_type = content_type
            .filter(|t| t.starts_with("video/"))
            .ok_or(FetchError::NotAVideo)?;
        let too_big = |size| over_limit(size, max_video, max_total);
        if let Some(error) = response
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .and_then(too_big)
        {
            return Err(error);
        }
        let mut file = tokio::fs::File::create(dest)
            .await
            .map_err(|_| FetchError::Failed)?;
        let mut size = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| FetchError::from(e.without_url()))?
        {
            size += chunk.len() as u64;
            if let Some(error) = too_big(size) {
                return Err(error);
            }
            file.write_all(&chunk)
                .await
                .map_err(|_| FetchError::Failed)?;
        }
        file.flush().await.map_err(|_| FetchError::Failed)?;
        Ok(Fetched { size, content_type })
    }
}

fn cookie_header(cookies: &Cookies) -> Result<HeaderValue, FetchError> {
    let pairs: Vec<String> = cookies.iter().map(|(n, v)| format!("{n}={v}")).collect();
    let mut value = HeaderValue::from_str(&pairs.join("; ")).map_err(|_| FetchError::Failed)?;
    value.set_sensitive(true);
    Ok(value)
}

/// A listing or page that is too long is no video that is too large.
fn not_a_video_limit(error: FetchError) -> FetchError {
    match error {
        FetchError::TooLarge => FetchError::Failed,
        e => e,
    }
}

fn redirect_target(from: &url::Url, response: &reqwest::Response) -> Result<url::Url, FetchError> {
    response
        .headers()
        .get(LOCATION)
        .and_then(|l| l.to_str().ok())
        .and_then(|l| from.join(l).ok())
        .ok_or(FetchError::Failed)
}

/// Why a video of `size` bytes is over its limit (`max_video`) or the room
/// the storage cap has left (`max_total`).
pub fn over_limit(size: u64, max_video: u64, max_total: u64) -> Option<FetchError> {
    if size > max_video {
        Some(FetchError::TooLarge)
    } else if size > max_total {
        Some(FetchError::StorageFull)
    } else {
        None
    }
}

/// The body of `response`, which is refused as soon as it is longer than
/// `max_bytes`.
pub async fn read_limited(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(FetchError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| FetchError::from(e.without_url()))?
    {
        if body.len() + chunk.len() > max_bytes {
            return Err(FetchError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// What the worker takes from the deployment. Whether downloads happen at all
/// and the size limits are system settings, read from the database.
#[derive(Debug, Clone, Copy)]
pub struct DownloadSettings {
    pub ip_policy: IpPolicy,
}

impl Default for DownloadSettings {
    /// The production settings: strict addresses.
    fn default() -> Self {
        Self {
            ip_policy: IpPolicy::Strict,
        }
    }
}

/// The download worker's handle: the settings and its wake-up.
pub struct VideoDownloads {
    pub settings: DownloadSettings,
    wake: Notify,
}

impl VideoDownloads {
    pub fn new(settings: DownloadSettings) -> Arc<Self> {
        Arc::new(Self {
            settings,
            wake: Notify::new(),
        })
    }

    /// Asks the worker to look at the queue now.
    pub fn trigger(&self) {
        self.wake.notify_one();
    }

    /// Starts the worker. Unfinished downloads of a stopped server are queued
    /// again and half-written files removed. The worker reads the switches from
    /// the database at every step, so it notices a change without a restart.
    pub fn start(self: &Arc<Self>, db: ReloadableSqlite, data_path: PathBuf) {
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(e) = this.recover(&db, &data_path).await {
                warn!("Cannot recover the video downloads: {e}");
            }
            loop {
                if let Err(e) = this.process_queue(&db, &data_path).await {
                    warn!("Video download queue failed: {e}");
                }
                tokio::select! {
                    () = this.wake.notified() => {}
                    () = tokio::time::sleep(POLL) => {}
                }
            }
        });
    }

    async fn recover(&self, db: &ReloadableSqlite, data_path: &Path) -> sqlx::Result<()> {
        let pool = db.get().await.clone();
        sqlx::query(
            "UPDATE video_applications SET download_state = 'queued'
            WHERE download_state = 'downloading'",
        )
        .execute(&pool)
        .await?;
        if let Ok(mut entries) = tokio::fs::read_dir(data_path.join(DOWNLOADS_DIR)).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                if entry.path().extension().is_some_and(|e| e == "part") {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        }
        Ok(())
    }

    /// Downloads every queued application, one after the other, while the
    /// system setting and the event's video qualification allow it. Never
    /// holds a database connection across a download.
    pub async fn process_queue(&self, db: &ReloadableSqlite, data_path: &Path) -> eyre::Result<()> {
        let fetcher = Fetcher::new(self.settings.ip_policy).map_err(|e| eyre::eyre!("{e}"))?;
        loop {
            let pool = db.get().await.clone();
            let active: bool = sqlx::query_scalar(
                "SELECT s.video_downloads AND q.enabled
                FROM system_settings s, video_qualification_settings q
                WHERE s.id = 1 AND q.id = 1",
            )
            .fetch_one(&pool)
            .await?;
            if !active {
                return Ok(());
            }
            let next: Option<(Uuid, String, Option<String>, i64)> = sqlx::query_as(
                "SELECT id, video_url, share_password, download_generation
                FROM video_applications
                WHERE download_state = 'queued'
                ORDER BY updated_at, id LIMIT 1",
            )
            .fetch_optional(&pool)
            .await?;
            let Some((id, url, password, generation)) = next else {
                return Ok(());
            };
            let claimed = sqlx::query(
                "UPDATE video_applications SET download_state = 'downloading'
                WHERE id = ? AND download_generation = ? AND download_state = 'queued'",
            )
            .bind(id)
            .bind(generation)
            .execute(&pool)
            .await?;
            if claimed.rows_affected() == 0 {
                continue;
            }
            let outcome = self
                .download_one(&fetcher, &pool, data_path, &url, password.as_deref())
                .await;
            self.store(&pool, data_path, id, generation, outcome)
                .await?;
        }
    }

    async fn download_one(
        &self,
        fetcher: &Fetcher,
        pool: &sqlx::SqlitePool,
        data_path: &Path,
        url: &str,
        club_password: Option<&str>,
    ) -> Result<(String, Fetched, bool), (FetchError, bool)> {
        let sources = load_sources(pool)
            .await
            .map_err(|_| (FetchError::Failed, false))?;
        let plan = plan_download(url, &sources.0, &sources.1, club_password)
            .map_err(|_| (FetchError::Blocked, false))?;
        // The storage cap counts the uploaded videos too.
        let used: i64 = sqlx::query_scalar(
            "SELECT (SELECT COALESCE(SUM(video_size), 0) FROM video_applications)
                + (SELECT COALESCE(SUM(size), 0) FROM act_video_uploads)",
        )
        .fetch_one(pool)
        .await
        .map_err(|_| (FetchError::Failed, plan.club_password))?;
        // Read for every download, so a change counts without a restart.
        let limits = system_settings::get(pool)
            .await
            .map_err(|_| (FetchError::Failed, plan.club_password))?;
        let room = limits
            .video_storage_cap()
            .map_or(u64::MAX, |cap| cap.saturating_sub(used.max(0) as u64));
        let dir = data_path.join(DOWNLOADS_DIR);
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|_| (FetchError::Failed, plan.club_password))?;
        let name = Uuid::now_v7().to_string();
        let part = dir.join(format!("{name}.part"));
        let fetched = fetcher
            .fetch(&plan, &part, limits.video_max_size(), room)
            .await
            .map_err(|e| (e, plan.club_password))?;
        tokio::fs::rename(&part, dir.join(&name))
            .await
            .map_err(|_| (FetchError::Failed, plan.club_password))?;
        Ok((name, fetched, plan.club_password))
    }

    /// Stores the result if the application is still at the generation the
    /// download started with; otherwise the copy is obsolete and removed.
    async fn store(
        &self,
        pool: &sqlx::SqlitePool,
        data_path: &Path,
        id: Uuid,
        generation: i64,
        outcome: Result<(String, Fetched, bool), (FetchError, bool)>,
    ) -> sqlx::Result<()> {
        let now = OffsetDateTime::now_utc();
        match outcome {
            Ok((name, fetched, _)) => {
                let stored = sqlx::query(
                    "UPDATE video_applications SET download_state = 'ready', download_error = NULL,
                        video_file = ?, video_size = ?, video_content_type = ?, downloaded_at = ?
                    WHERE id = ? AND download_generation = ? AND download_state = 'downloading'",
                )
                .bind(&name)
                .bind(fetched.size as i64)
                .bind(&fetched.content_type)
                .bind(now)
                .bind(id)
                .bind(generation)
                .execute(pool)
                .await?;
                if stored.rows_affected() == 0 {
                    remove_video_file(data_path, &name).await;
                } else {
                    info!(
                        "Downloaded the video of application {id} ({} bytes)",
                        fetched.size
                    );
                }
            }
            Err((error, club_password)) => {
                let state = if error == FetchError::Unauthorized && club_password {
                    "needs_password"
                } else {
                    "failed"
                };
                warn!("Video download of application {id} failed: {error}");
                sqlx::query(
                    "UPDATE video_applications SET download_state = ?, download_error = ?
                    WHERE id = ? AND download_generation = ? AND download_state = 'downloading'",
                )
                .bind(state)
                .bind(error.to_string())
                .bind(id)
                .bind(generation)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }
}

/// The Nextcloud profiles and share roots of every scope as the planner takes
/// them.
async fn load_sources(pool: &sqlx::SqlitePool) -> sqlx::Result<(Vec<Profile>, Vec<ShareRoot>)> {
    let profile_rows: Vec<(Uuid, String, String, String)> =
        sqlx::query_as("SELECT id, instance_url, username, app_password FROM nextcloud_profiles")
            .fetch_all(pool)
            .await?;
    let profile = |id: Uuid| {
        profile_rows
            .iter()
            .find(|p| p.0 == id)
            .map(|(_, instance_url, username, app_password)| Profile {
                instance_url: instance_url.clone(),
                username: username.clone(),
                app_password: app_password.clone(),
            })
    };
    // instance URL, token, password, profile, folder.
    type Root = (String, String, Option<String>, Option<Uuid>, Option<String>);
    let roots: Vec<Root> = sqlx::query_as(
        "SELECT instance_url, share_token, password, profile_id, folder_path FROM video_share_roots",
    )
    .fetch_all(pool)
    .await?;
    let roots = roots
        .into_iter()
        .map(
            |(instance_url, token, password, profile_id, folder)| ShareRoot {
                instance_url,
                token,
                password,
                mapped: profile_id.and_then(profile).zip(folder),
            },
        )
        .collect();
    let profiles = profile_rows
        .iter()
        .map(|(_, instance_url, username, app_password)| Profile {
            instance_url: instance_url.clone(),
            username: username.clone(),
            app_password: app_password.clone(),
        })
        .collect();
    Ok((profiles, roots))
}

/// Sets the application's video URL to another one, throws the downloaded copy
/// away and queues the download again; the generation is bumped so a running
/// download is dropped. Returns the name of the old copy; the caller removes
/// the file with [`remove_video_file`] after the commit.
pub async fn change_video_url(
    conn: &mut sqlx::SqliteConnection,
    application_id: Uuid,
    video_url: &str,
) -> sqlx::Result<Option<String>> {
    let old: Option<String> =
        sqlx::query_scalar("SELECT video_file FROM video_applications WHERE id = ?")
            .bind(application_id)
            .fetch_one(&mut *conn)
            .await?;
    sqlx::query(
        "UPDATE video_applications SET video_url = ?, download_state = 'queued',
            download_error = NULL, video_file = NULL, video_size = NULL,
            video_content_type = NULL, downloaded_at = NULL, video_deleted_at = NULL,
            download_generation = download_generation + 1
        WHERE id = ?",
    )
    .bind(video_url)
    .bind(application_id)
    .execute(conn)
    .await?;
    Ok(old)
}

/// A stored copy's name is a UUID, written by the worker; never a path.
pub fn is_video_name(name: &str) -> bool {
    name.len() == 36 && Uuid::parse_str(name).is_ok()
}

/// The copy `name` in the data folder.
pub fn video_path(data_path: &Path, name: &str) -> PathBuf {
    data_path.join(DOWNLOADS_DIR).join(name)
}

/// Removes a stored copy; a failure only leaves an unused file.
pub async fn remove_video_file(data_path: &Path, name: &str) {
    if is_video_name(name)
        && let Err(e) = tokio::fs::remove_file(video_path(data_path, name)).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        warn!("Cannot remove a downloaded video: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocked(ip: &str) -> bool {
        is_blocked_ip(ip.parse().unwrap(), IpPolicy::Strict)
    }

    #[test]
    fn internal_addresses_are_blocked_public_ones_are_not() {
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00:ec2::254",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
        ] {
            assert!(blocked(ip), "{ip}");
        }
        for ip in ["93.184.216.34", "8.8.8.8", "172.32.0.1", "2606:4700::1111"] {
            assert!(!blocked(ip), "{ip}");
        }
    }

    #[test]
    fn the_test_policy_allows_only_loopback() {
        let allow = |ip: &str| !is_blocked_ip(ip.parse().unwrap(), IpPolicy::AllowLoopback);
        assert!(allow("127.0.0.1") && allow("::1"));
        assert!(!allow("10.0.0.1") && !allow("169.254.169.254") && !allow("fe80::1"));
    }

    #[tokio::test]
    async fn a_name_that_resolves_inside_gets_no_address() {
        let resolve = |policy| GuardedResolver(policy).resolve("localhost".parse().unwrap());
        assert!(resolve(IpPolicy::Strict).await.is_err());
        assert!(resolve(IpPolicy::AllowLoopback).await.is_ok());
    }

    #[test]
    fn urls_are_checked_before_a_request() {
        let ok = |url: &str| check_url(&url::Url::parse(url).unwrap(), IpPolicy::Strict);
        assert!(ok("https://example.org/v.mp4").is_ok());
        assert!(ok("http://93.184.216.34:8080/v.mp4").is_ok());
        for url in [
            "ftp://example.org/v",
            "file:///etc/passwd",
            "http://127.0.0.1/",
            "http://localhost/",
            "http://app.localhost/",
            "http://[::1]/",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://user:pw@example.org/",
            "http://[::ffff:192.168.0.1]/",
        ] {
            assert_eq!(ok(url), Err(FetchError::Blocked), "{url}");
        }
    }

    fn profile() -> Profile {
        Profile {
            instance_url: "https://cloud.example.org/".into(),
            username: "reader".into(),
            app_password: "app-pw".into(),
        }
    }

    fn root(mapped: bool) -> ShareRoot {
        ShareRoot {
            instance_url: "https://share.example.org/nc".into(),
            token: "abc".into(),
            password: Some("root-pw".into()),
            mapped: mapped.then(|| (profile(), "Videos 2027".to_string())),
        }
    }

    fn plan(url: &str, club: Option<&str>) -> Result<DownloadPlan, &'static str> {
        plan_download(url, &[profile()], &[root(false)], club)
    }

    fn creds(user: &str, password: &str) -> Option<Credentials> {
        Some(Credentials {
            username: user.into(),
            password: password.into(),
        })
    }

    fn share(page: &str, password: &str) -> Option<PublicShare> {
        Some(PublicShare {
            page: page.into(),
            password: Some(password.into()),
        })
    }

    #[test]
    fn plain_links_are_fetched_as_they_are_without_credentials() {
        let p = plan("https://example.org/v.mp4", Some("x")).unwrap();
        assert_eq!(p.url, "https://example.org/v.mp4");
        assert_eq!(p.credentials, None);
        assert!(!p.club_password);
        assert_eq!(p.share, None);
        assert!(plan("ftp://example.org/v.mp4", None).is_err());
        assert!(plan("nope", None).is_err());
    }

    #[test]
    fn a_profiles_dav_url_gets_that_profiles_credentials() {
        let url = "https://cloud.example.org/remote.php/dav/files/reader/v.mp4";
        let p = plan(url, None).unwrap();
        assert_eq!(p.credentials, creds("reader", "app-pw"));
        assert!(!p.club_password);
        // Another instance's DAV URL is a plain link: no credentials.
        let other = plan(&url.replace("cloud", "evil"), None).unwrap();
        assert_eq!(other.credentials, None);
    }

    #[test]
    fn a_configured_share_uses_its_root_password_never_the_clubs() {
        let p = plan("https://share.example.org/nc/s/abc", Some("club-pw")).unwrap();
        assert_eq!(
            p.url,
            "https://share.example.org/nc/public.php/dav/files/abc"
        );
        assert_eq!(
            p.share,
            share("https://share.example.org/nc/index.php/s/abc", "root-pw")
        );
        assert!(!p.club_password);
    }

    #[test]
    fn a_mapped_share_is_read_through_the_profiles_folder() {
        let p = plan_download(
            "https://share.example.org/nc/s/abc?path=/Kuer&files=v%C3%AD.mp4",
            &[],
            &[root(true)],
            None,
        )
        .unwrap();
        assert_eq!(
            p.url,
            "https://cloud.example.org/remote.php/dav/files/reader/Videos%202027/Kuer/v%C3%AD.mp4"
        );
        assert_eq!(p.credentials, creds("reader", "app-pw"));
    }

    #[test]
    fn a_direct_file_link_of_a_share_is_fetched_like_its_share_link() {
        let p = plan(
            "https://share.example.org/nc/public.php/dav/files/abc/Kuer/v%C3%AD.mp4",
            Some("club-pw"),
        )
        .unwrap();
        assert_eq!(
            p.url,
            "https://share.example.org/nc/public.php/dav/files/abc/Kuer/v%C3%AD.mp4"
        );
        assert_eq!(
            p.share,
            share("https://share.example.org/nc/index.php/s/abc", "root-pw")
        );
        let mapped = plan_download(
            "https://share.example.org/nc/public.php/dav/files/abc/Kuer/v%C3%AD.mp4",
            &[],
            &[root(true)],
            None,
        )
        .unwrap();
        assert_eq!(
            mapped.url,
            "https://cloud.example.org/remote.php/dav/files/reader/Videos%202027/Kuer/v%C3%AD.mp4"
        );
        // A path can't leave the share's folder: an encoded `../` is refused,
        // and a plain `..` the URL parser resolves no longer names this share.
        assert!(
            plan_download(
                "https://share.example.org/nc/public.php/dav/files/abc/%2E%2E%2Fx.mp4",
                &[],
                &[root(true)],
                None,
            )
            .is_err()
        );
        let resolved = plan(
            "https://share.example.org/nc/public.php/dav/files/abc/%2E%2E/x.mp4",
            None,
        )
        .unwrap();
        assert_eq!(resolved.credentials, None);
    }

    #[test]
    fn an_unknown_share_gets_the_clubs_password_for_that_url_only() {
        let p = plan("https://other.example.org/index.php/s/xyz", Some("club-pw")).unwrap();
        assert_eq!(p.url, "https://other.example.org/public.php/dav/files/xyz");
        assert_eq!(
            p.share,
            share("https://other.example.org/index.php/s/xyz", "club-pw")
        );
        assert!(p.club_password);
        let none = plan("https://other.example.org/s/xyz", None).unwrap();
        assert_eq!(none.share.unwrap().password, None);
        assert!(none.club_password);
    }

    #[test]
    fn a_share_path_cannot_leave_the_share_or_folder() {
        for url in [
            "https://share.example.org/nc/s/abc?path=/../../secret",
            "https://share.example.org/nc/s/abc?files=..%2Fx",
            "https://share.example.org/nc/s/abc?path=a/../..",
        ] {
            assert!(plan(url, None).is_err(), "{url}");
            assert!(
                plan_download(url, &[], &[root(true)], None).is_err(),
                "{url}"
            );
        }
    }

    #[test]
    fn stored_names_are_uuids() {
        assert!(is_video_name(&Uuid::now_v7().to_string()));
        for bad in ["", "..", "a/b", "x.part", "../../etc/passwd"] {
            assert!(!is_video_name(bad), "{bad}");
        }
    }
}
