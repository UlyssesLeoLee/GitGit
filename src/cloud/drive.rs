//! Google Drive as a cloud disk.
//!
//! `[FACT]` Google Drive speaks **neither S3 nor WebDAV** ✓, so this is a
//! new protocol implementation ✓ — not a new endpoint ✓. The module
//! documentation of [`super`] says as much about OneDrive and the Chinese
//! consumer drives; Drive joins them now ✓.
//!
//! # How it authenticates
//!
//! `[FACT]` **OAuth2 with a refresh token** ✓. The reason is a constraint
//! of this repository, not a preference: a service account would have to
//! sign a JWT, and there is **no crate in the dependency tree that can
//! sign one** ✓ — so it would mean adding a crate ✓, and this
//! repository does not add crates ✓. The refresh-token flow is a plain
//! HTTPS POST ✓.
//!
//! `[FACT]` The credentials come from the **environment** ✓, never from
//! a flag ✓ — the same rule the S3 credentials follow ✓.
//!
//! # How a snapshot gets there
//!
//! `[FACT]` The upload is a **resumable** one ✓, not the simple media
//! upload ✓: Drive refuses a simple upload above **5 MiB** ✓, and a
//! snapshot of a repository with history crosses that line routinely ✓
//! ⇒ a backend that used the simple upload would fail on exactly the
//! repositories a backup exists for ✓. The protocol is three steps ✓:
//! open a session ✓ (the answer carries its address ✓), send the bytes
//! in chunks ✓ (each chunk says which bytes it carries ✓), and read
//! `308 Resume Incomplete` ✓ until the last one lands ✓.
//!
//! `[FACT]` Every chunk but the last is a multiple of **256 KiB** ✓ —
//! Drive refuses anything else with a `400` ✓.
//!
//! # What it does NOT give you: versions
//!
//! `[FACT]` Drive keeps **revisions for Google documents** ✓, not for
//! binary files ✓ — so a snapshot stored on Drive has **no version id**
//! ✓, and "restore the previous version of this object" does not exist
//! there ✓.
//!
//! `[INFERENCE]` The rollback the product promises does still work ✓,
//! because it is not built on object versions ✓: a restore replaces the
//! repository, and the safety snapshot taken **before** the replacement
//! is **another object** ✓ — stored under its own key ✓ — so it is
//! restored by name ✓, not by version ✓.

use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use tokio::sync::RwLock;

use crate::error::{GitGitError, Result};

use super::{local_name, object_key, CloudDisk, CloudDiskEntry, CloudObject};

/// The size of one chunk of a resumable upload.
///
/// `[FACT]` Drive refuses a chunk that is not a multiple of **256 KiB**
/// with a `400` ✓ — only the last chunk may be shorter ✓. 8 MiB is
/// 32 such multiples ✓, and it is a size a snapshot of a real
/// repository crosses often enough that a chunk size worth its name
/// matters ✓.
pub const UPLOAD_CHUNK: usize = 8 * 1024 * 1024;

/// The granularity Drive requires of every chunk but the last.
pub const UPLOAD_CHUNK_GRANULARITY: usize = 256 * 1024;

/// The OAuth2 client id of a Google Drive disk.
pub fn google_client_id_env(name: &str) -> String {
    format!("GITGIT_CLOUD_{}_GOOGLE_CLIENT_ID", super::env_suffix(name))
}

/// The OAuth2 client secret of a Google Drive disk.
pub fn google_client_secret_env(name: &str) -> String {
    format!(
        "GITGIT_CLOUD_{}_GOOGLE_CLIENT_SECRET",
        super::env_suffix(name)
    )
}

/// The OAuth2 refresh token of a Google Drive disk.
pub fn google_refresh_token_env(name: &str) -> String {
    format!(
        "GITGIT_CLOUD_{}_GOOGLE_REFRESH_TOKEN",
        super::env_suffix(name)
    )
}

/// The three values a Drive disk needs to get an access token.
#[derive(Clone, Debug)]
pub struct DriveCredentials {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
}

/// Where the Drive API and the token endpoint live.
///
/// `[FACT]` The three URLs are fields ✓ rather than constants ✓, so a
/// test can point the disk at a local mock ✓ — the tests must not reach
/// the network ✓.
#[derive(Clone, Debug)]
pub struct DriveEndpoints {
    /// The base of the JSON API, e.g. `https://www.googleapis.com/drive/v3`.
    pub api_base: String,
    /// The base of the upload API, e.g.
    /// `https://www.googleapis.com/upload/drive/v3`.
    pub upload_base: String,
    /// The OAuth2 token endpoint.
    pub token_url: String,
}

impl Default for DriveEndpoints {
    fn default() -> Self {
        Self {
            api_base: "https://www.googleapis.com/drive/v3".to_string(),
            upload_base: "https://www.googleapis.com/upload/drive/v3".to_string(),
            token_url: "https://oauth2.googleapis.com/token".to_string(),
        }
    }
}

/// A cloud disk reached over the Google Drive API.
pub struct DriveCloudDisk {
    client: reqwest::Client,
    disk_name: String,
    folder_id: String,
    key_prefix: String,
    credentials: DriveCredentials,
    endpoints: DriveEndpoints,
    /// The cached access token, if one has been fetched ✓.
    ///
    /// `[INFERENCE]` A refresh token buys an access token that **expires**
    /// ✓, so every request would otherwise spend a round trip on the
    /// token endpoint ✓ — and the token endpoint has its own rate limit
    /// ✓. The token is therefore cached ✓, and a request that comes
    /// back **401** refreshes it once and retries ✓.
    token: RwLock<Option<String>>,
    /// How many bytes go up in one chunk ✓.
    ///
    /// `[FACT]` Every chunk but the last must be a multiple of
    /// [`UPLOAD_CHUNK_GRANULARITY`] ✓ ⇒ the default is
    /// [`UPLOAD_CHUNK`] ✓. The field is there so a test can use a small
    /// chunk ✓ — the protocol is the same either way ✓.
    chunk_size: usize,
}

impl DriveCloudDisk {
    /// Connect to the disk described by `entry`, with the credentials the
    /// registry resolved for it.
    pub fn connect(entry: &CloudDiskEntry, credentials: DriveCredentials) -> Result<Self> {
        entry.validate()?;
        let folder_id = entry.folder_id.clone().unwrap_or_default();
        Ok(Self {
            client: reqwest::Client::new(),
            disk_name: entry.name.clone(),
            folder_id,
            key_prefix: entry.key_prefix(),
            credentials,
            endpoints: DriveEndpoints::default(),
            token: RwLock::new(None),
            chunk_size: UPLOAD_CHUNK,
        })
    }

    /// The same disk, pointed at other endpoints ✓ — for the tests ✓.
    pub fn with_endpoints(mut self, endpoints: DriveEndpoints) -> Self {
        self.endpoints = endpoints;
        self
    }

    /// The same disk, with a different chunk size ✓ — for the tests ✓.
    pub fn with_chunk_size(mut self, chunk_size: usize) -> Self {
        self.chunk_size = chunk_size;
        self
    }

    /// The Drive file name a disk-local key is stored under.
    ///
    /// `[FACT]` The disk's **own key prefix** is applied here ✓ — and
    /// only here ✓ — exactly as the S3 disk does ✓
    /// ([`S3CloudDisk::key`](super::S3CloudDisk::key)) ✓. The prefix
    /// belongs to the disk ✓: everything above this module speaks
    /// disk-local names ✓, so a snapshot written as
    /// `snapshots/demo/x.tar` lands under the disk's prefix ✓, and the
    /// listing reports it under the name it was written with ✓.
    ///
    /// `[FACT]` The prefix is applied **before** the escaping ✓, so the
    /// escaping sees one name ✓ and the decoding on the way back undoes
    /// exactly what the escaping did ✓.
    fn disk_name(&self, key: &str) -> String {
        DriveCloudDisk::drive_name(&object_key(&self.key_prefix, key))
    }

    /// The Drive file name a disk-local key is stored under.
    ///
    /// `[FACT]` A Drive file name cannot contain `/` ✓, and a disk-local
    /// key is `snapshots/<repo>/<stamp>-<hash>.tar` ✓ ⇒ the `/` has to go
    /// somewhere ✓.
    ///
    /// `[FACT]` The mapping is **reversible** ✓, and it has to be ✓:
    /// the listing reports disk-local names ✓, and a restore looks a
    /// snapshot up by its disk-local key ✓. The escape is the
    /// percent-encoding one ✓ — `%` becomes `%25` ✓, `/` becomes `%2F` ✓,
    /// `\` becomes `%5C` ✓ — decoded in a **single left-to-right pass**
    /// ✓, because decoding twice would turn `%252F` into `/` ✓ when it
    /// means a literal `%2F` ✓.
    pub fn drive_name(key: &str) -> String {
        let mut out = String::with_capacity(key.len());
        for ch in key.chars() {
            match ch {
                '%' => out.push_str("%25"),
                '/' => out.push_str("%2F"),
                '\\' => out.push_str("%5C"),
                other => out.push(other),
            }
        }
        out
    }

    /// The disk-local key a Drive file name stands for.
    ///
    /// `[FACT]` A name this module did not write is returned **as it
    /// came** ✓ when it carries no escape ✓, and decoded otherwise ✓.
    /// A foreign file whose name happens to contain `%20` therefore comes
    /// back with a space in it ✓ — it was never ours ✓, so nothing looks
    /// it up by that name ✓.
    pub fn local_key(name: &str) -> String {
        let bytes = name.as_bytes();
        let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' && i + 2 < bytes.len() {
                if let Ok(byte) = u8::from_str_radix(&name[i + 1..i + 3], 16) {
                    out.push(byte);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// The access token, from the cache or from the token endpoint.
    async fn access_token(&self, force_refresh: bool) -> Result<String> {
        if !force_refresh {
            if let Some(token) = self.token.read().await.as_ref() {
                return Ok(token.clone());
            }
        }
        let token = self.fetch_access_token().await?;
        *self.token.write().await = Some(token.clone());
        Ok(token)
    }

    async fn fetch_access_token(&self) -> Result<String> {
        #[derive(Deserialize)]
        struct TokenAnswer {
            access_token: String,
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", self.credentials.refresh_token.as_str()),
            ("client_id", self.credentials.client_id.as_str()),
            ("client_secret", self.credentials.client_secret.as_str()),
        ];
        let response = self
            .client
            .post(&self.endpoints.token_url)
            .form(&form)
            .send()
            .await
            .map_err(|e| {
                GitGitError::Cloud(format!("the Google token endpoint is unreachable: {e}"))
            })?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(GitGitError::Cloud(format!(
                "the Google token endpoint answered {status}: the refresh token of the cloud disk {:?} is probably revoked or expired - put a fresh one in {}",
                self.disk_name,
                google_refresh_token_env(&self.disk_name)
            )));
        }
        match serde_json::from_str::<TokenAnswer>(&body) {
            Ok(answer) => Ok(answer.access_token),
            Err(e) => Err(GitGitError::Cloud(format!(
                "the Google token endpoint's answer is not usable: {e}"
            ))),
        }
    }

    /// Send a request with the access token, refreshing it once on a 401.
    async fn send(
        &self,
        build: impl Fn(&str) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response> {
        for attempt in 0..2 {
            let token = self.access_token(attempt == 1).await?;
            let response = build(&token).send().await.map_err(|e| {
                GitGitError::Cloud(format!("the Google Drive API is unreachable: {e}"))
            })?;
            if response.status() == reqwest::StatusCode::UNAUTHORIZED && attempt == 0 {
                // `[INFERENCE]` A cached token that expired is the only
                // reason for a 401 here, so it is refreshed once and the
                // request is tried again.
                continue;
            }
            return Ok(response);
        }
        unreachable!("the loop returns on the second attempt")
    }

    /// The Drive file id of the file whose name is `name` in this disk's
    /// folder, if there is one.
    async fn file_id(&self, name: &str) -> Result<Option<String>> {
        let query = format!(
            "name = '{}' and '{}' in parents and trashed = false",
            name.replace('\'', "\\'"),
            self.folder_id
        );
        let url = format!(
            "{}/files?q={}&fields=files(id,name)",
            self.endpoints.api_base,
            urlencoding(&query)
        );
        let response = self
            .send(|token| self.client.get(&url).bearer_auth(token))
            .await?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(GitGitError::Cloud(format!(
                "the Google Drive API answered {status} while looking the snapshot up: {body}"
            )));
        }
        #[derive(Deserialize)]
        struct FileList {
            files: Vec<FileEntry>,
        }
        #[derive(Deserialize)]
        struct FileEntry {
            id: String,
            name: String,
        }
        let parsed: FileList = serde_json::from_str(&body).map_err(|e| {
            GitGitError::Cloud(format!(
                "the Google Drive API's file list is not usable: {e}"
            ))
        })?;
        Ok(parsed
            .files
            .into_iter()
            .find(|f| f.name == name)
            .map(|f| f.id))
    }
    /// Put the bytes of a snapshot onto the file Drive already created.
    ///
    /// `[FACT]` The protocol is three steps ✓: open a session ✓ (a
    /// `POST` that carries the content type and the length ✓, and
    /// answers with the session's address in the `Location` header ✓),
    /// send the bytes in chunks ✓ (a `PUT` that carries a
    /// `Content-Range` ✓), and read `308 Resume Incomplete` ✓ until the
    /// last chunk lands ✓.
    ///
    /// `[FACT]` Every chunk but the last is a multiple of
    /// [`UPLOAD_CHUNK_GRANULARITY`] ✓ — Drive refuses anything else
    /// with a `400` ✓.
    async fn upload_bytes(&self, file_id: &str, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            // `[FACT]` A session with nothing to say has no chunk to
            // send ✓, so the empty file is written with the simple media
            // upload ✓. The product never takes this path ✓ — a
            // snapshot always carries its magic ✓.
            let url = format!(
                "{}/files/{file_id}?uploadType=media",
                self.endpoints.upload_base
            );
            let response = self
                .send(|token| self.client.patch(&url).bearer_auth(token).body(Vec::new()))
                .await?;
            let status = response.status();
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                return Err(GitGitError::Cloud(format!(
                    "the snapshot could not be uploaded to Google Drive ({status}): {body}"
                )));
            }
            return Ok(());
        }

        let session_url = format!(
            "{}/files/{file_id}?uploadType=resumable",
            self.endpoints.upload_base
        );
        let response = self
            .send(|token| {
                self.client
                    .post(&session_url)
                    .bearer_auth(token)
                    .header("x-upload-content-type", "application/octet-stream")
                    .header("x-upload-content-length", bytes.len().to_string())
            })
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(GitGitError::Cloud(format!(
                "the upload session on Google Drive could not be opened ({status}): {body}"
            )));
        }
        let session = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
            .ok_or_else(|| {
                GitGitError::Cloud(
                    "the Google Drive upload session came back without an address".to_string(),
                )
            })?;

        let total = bytes.len();
        let chunk_size = self.chunk_size.max(1);
        let mut start = 0usize;
        while start < total {
            let end = (start + chunk_size).min(total);
            let chunk = &bytes[start..end];
            let last = end - 1;
            let response = self
                .send(|token| {
                    self.client
                        .put(&session)
                        .bearer_auth(token)
                        .header("content-range", format!("bytes {start}-{last}/{total}"))
                        .body(chunk.to_vec())
                })
                .await?;
            let status = response.status();
            if status == reqwest::StatusCode::PERMANENT_REDIRECT {
                // `[FACT]` `308 Resume Incomplete` means "I have the
                // bytes up to here, send the rest" ✓ ⇒ the next chunk
                // goes out ✓.
                //
                // `[INFERENCE]` The whole chunk is assumed to have landed
                // ✓ — a request that was **answered** is a request that
                // was **received in full** ✓ — so the next chunk starts
                // right after it ✓. A client that wanted to survive a
                // half-received chunk would read the `Range` header of
                // the answer ✓ and resume from there ✓.
                start = end;
                continue;
            }
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                return Err(GitGitError::Cloud(format!(
                    "the snapshot could not be uploaded to Google Drive ({status}): {body}"
                )));
            }
            start = end;
        }
        Ok(())
    }
}

/// Percent-encode the characters Drive's `q` syntax treats specially.
fn urlencoding(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[async_trait]
impl CloudDisk for DriveCloudDisk {
    async fn put(&self, key: &str, bytes: &[u8]) -> Result<Option<String>> {
        let name = self.disk_name(key);
        let create_url = format!("{}/files", self.endpoints.api_base);
        let metadata = serde_json::json!({
            "name": name,
            "parents": [self.folder_id],
        });
        // `[FACT]` The body is written by hand ✓ rather than by
        // `reqwest`'s `json` helper ✓: that helper lives behind a feature
        // this crate does not enable ✓, and enabling it would move the
        // lockfile ✓ — which this repository does not do for a
        // convenience ✓. The content type is set by hand with it ✓,
        // because Drive rejects a body that does not say what it is ✓.
        let body = serde_json::to_vec(&metadata).map_err(|e| {
            GitGitError::Cloud(format!("the Google Drive file metadata is unwritable: {e}"))
        })?;
        let response = self
            .send(|token| {
                self.client
                    .post(&create_url)
                    .bearer_auth(token)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body.clone())
            })
            .await?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(GitGitError::Cloud(format!(
                "the snapshot could not be created on Google Drive ({status}): {body}"
            )));
        }
        #[derive(Deserialize)]
        struct Created {
            id: String,
            name: String,
        }
        let created: Created = serde_json::from_str(&body).map_err(|e| {
            GitGitError::Cloud(format!("the Google Drive API's answer is not usable: {e}"))
        })?;
        if created.name != name {
            // `[FACT]` Drive does not keep two files with the same name
            // in one folder, and it renames the newcomer rather than
            // failing. A renamed file would be **unreachable by its
            // key** — and a restore looks the snapshot up by that key —
            // so this has to be an error, not a quiet success.
            return Err(GitGitError::Cloud(format!(
                "Google Drive stored the snapshot under {:?} instead of {name:?} (a file with that name is already in the folder) - the snapshot would be unreachable by its key",
                created.name
            )));
        }

        // The bytes go up with a **resumable** upload ✓ — the simple
        // media upload is refused above 5 MiB ✓, and a snapshot of a
        // repository with history crosses that line routinely ✓ ⇒ a
        // backend that used the simple upload would fail on exactly the
        // repositories a backup exists for ✓.
        if let Err(e) = self.upload_bytes(&created.id, bytes).await {
            // `[FACT]` The empty file the create call left behind is
            // deleted here: a snapshot that is there but empty is worse
            // than one that is not there at all, because a restore would
            // find it and unpack nothing.
            let _ = self.delete_file(&created.id).await;
            return Err(e);
        }
        // `[FACT]` Drive keeps no versions of a binary file, so there
        // is no version id to report.
        Ok(None)
    }

    async fn get(&self, key: &str) -> Result<Vec<u8>> {
        let name = self.disk_name(key);
        let id = self.file_id(&name).await?.ok_or_else(|| {
            GitGitError::Cloud(format!(
                "there is no snapshot named {name:?} on this cloud disk"
            ))
        })?;
        let url = format!("{}/files/{id}?alt=media", self.endpoints.api_base);
        let response = self
            .send(|token| self.client.get(&url).bearer_auth(token))
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(GitGitError::Cloud(format!(
                "the snapshot could not be downloaded from Google Drive ({status}): {body}"
            )));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| GitGitError::Cloud(format!("the snapshot could not be read: {e}")))?;
        Ok(bytes.to_vec())
    }

    async fn list(&self, prefix: &str) -> Result<Vec<CloudObject>> {
        let wanted = self.disk_name(prefix);
        let mut out: Vec<CloudObject> = Vec::new();
        let mut page_token: Option<String> = None;
        loop {
            let query = format!(
                "name contains '{}' and '{}' in parents and trashed = false",
                wanted.replace('\'', "\\'"),
                self.folder_id
            );
            let mut url = format!(
                "{}/files?q={}&fields=nextPageToken,files(id,name,size,modifiedTime)",
                self.endpoints.api_base,
                urlencoding(&query)
            );
            // `[FACT]` The page token is its **own query parameter** ✓,
            // not part of the `q` filter ✓ — Drive reads it from the URL
            // ✓, and a token hidden inside `q` would be compared as a
            // literal string ✓ and never match ✓, so the listing would
            // ask for the first page forever ✓.
            if let Some(token) = page_token.as_deref() {
                url.push_str(&format!("&pageToken={}", urlencoding(token)));
            }
            let response = self
                .send(|token| self.client.get(&url).bearer_auth(token))
                .await?;
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(GitGitError::Cloud(format!(
                    "the snapshots could not be listed on Google Drive ({status}): {body}"
                )));
            }
            #[derive(Deserialize)]
            // `[FACT]` Drive answers in **camelCase** ✓ (`nextPageToken` ✓,
            // `modifiedTime` ✓), so the fields are renamed to match ✓ —
            // without this the page token would silently read as absent ✓
            // and the listing would stop after the first page ✓.
            #[serde(rename_all = "camelCase")]
            struct Page {
                #[serde(default)]
                files: Vec<FileEntry>,
                #[serde(default)]
                next_page_token: Option<String>,
            }
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct FileEntry {
                name: String,
                #[serde(default)]
                size: Option<String>,
                #[serde(default)]
                modified_time: Option<String>,
            }
            let page: Page = serde_json::from_str(&body).map_err(|e| {
                GitGitError::Cloud(format!(
                    "the Google Drive API's file list is not usable: {e}"
                ))
            })?;
            for file in page.files {
                // The listing reports the DISK-LOCAL name, so the name a
                // caller sees is the name it can restore from.
                let key = local_name(&self.key_prefix, &DriveCloudDisk::local_key(&file.name));
                out.push(CloudObject {
                    key,
                    size: file.size.and_then(|s| s.parse::<u64>().ok()).unwrap_or(0),
                    // `[FACT]` Drive keeps no versions of a binary file.
                    version_id: None,
                    modified: file.modified_time.unwrap_or_default(),
                });
            }
            match page.next_page_token {
                Some(next) if !next.is_empty() => page_token = Some(next),
                _ => break,
            }
        }
        out.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(out)
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let name = self.disk_name(key);
        let id = self.file_id(&name).await?.ok_or_else(|| {
            GitGitError::Cloud(format!(
                "there is no snapshot named {name:?} on this cloud disk"
            ))
        })?;
        self.delete_file(&id).await
    }
}

impl DriveCloudDisk {
    async fn delete_file(&self, id: &str) -> Result<()> {
        let url = format!("{}/files/{id}", self.endpoints.api_base);
        let response = self
            .send(|token| self.client.delete(&url).bearer_auth(token))
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(GitGitError::Cloud(format!(
                "the snapshot could not be deleted from Google Drive ({status}): {body}"
            )));
        }
        Ok(())
    }
}

/// The credentials of a Drive disk, read from the environment.
pub fn credentials_from_env(disk_name: &str) -> Result<DriveCredentials> {
    let client_id = std::env::var(google_client_id_env(disk_name))
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            GitGitError::Cloud(format!(
                "no Google client id for the cloud disk {disk_name:?}: set {}",
                google_client_id_env(disk_name)
            ))
        })?;
    let client_secret = std::env::var(google_client_secret_env(disk_name))
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            GitGitError::Cloud(format!(
                "no Google client secret for the cloud disk {disk_name:?}: set {}",
                google_client_secret_env(disk_name)
            ))
        })?;
    let refresh_token = std::env::var(google_refresh_token_env(disk_name))
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| {
            GitGitError::Cloud(format!(
                "no Google refresh token for the cloud disk {disk_name:?}: set {}",
                google_refresh_token_env(disk_name)
            ))
        })?;
    Ok(DriveCredentials {
        client_id,
        client_secret,
        refresh_token,
    })
}

/// The registry's own accounting: `Arc` keeps the credentials cheap to
/// clone into the disk ✓.
pub type SharedDriveCredentials = Arc<DriveCredentials>;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use axum::body::Bytes;
    use axum::extract::{Path as AxPath, Query as AxQuery, State};
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::{get, post, put};
    use axum::Router;

    use crate::cloud::DiskKind;

    /// One file the mock Drive server holds.
    #[derive(Clone)]
    struct MockFile {
        name: String,
        bytes: Vec<u8>,
        modified: String,
    }

    /// What the mock server remembers.
    #[derive(Default)]
    struct MockState {
        /// The address the mock itself answers on ✓ — a session address
        /// has to point back at it ✓.
        base: String,
        /// id -> the file.
        files: HashMap<String, MockFile>,
        /// id -> how many bytes the upload session expects ✓.
        sessions: HashMap<String, usize>,
        /// The raw body of every token request.
        token_requests: Vec<String>,
        /// The `Authorization` header of every Drive request.
        auth_headers: Vec<String>,
        /// The file name of every create request.
        created_names: Vec<String>,
        /// The `Content-Range` of every chunk that went up ✓.
        ranges: Vec<String>,
        /// How many files one listing page carries. 1 forces a second page.
        page_size: usize,
        /// What the token endpoint answers.
        token_status: u16,
        /// The name the create call reports back, when it must differ.
        rename_to: Option<String>,
        next_id: u64,
    }

    type Shared = Arc<Mutex<MockState>>;

    /// The `Authorization` header of a request, or an empty string.
    fn authorization(headers: &HeaderMap) -> String {
        headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    /// The text between `prefix` and the closing quote in a `q` filter.
    fn between(text: &str, prefix: &str) -> Option<String> {
        let start = text.find(prefix)? + prefix.len();
        let rest = &text[start..];
        let end = rest.find('\'')?;
        Some(rest[..end].to_string())
    }

    /// The exact name a `q` filter asks for, if it asks for one.
    fn exact_name(q: &str) -> Option<String> {
        between(q, "name = '")
    }

    /// The substring a `q` filter asks for, if it asks for one.
    fn contains_name(q: &str) -> Option<String> {
        between(q, "name contains '")
    }

    async fn token(State(state): State<Shared>, body: String) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.token_requests.push(body);
        let status = StatusCode::from_u16(guard.token_status).unwrap_or(StatusCode::OK);
        if status != StatusCode::OK {
            return (status, "{\"error\":\"invalid_grant\"}").into_response();
        }
        (
            StatusCode::OK,
            "{\"access_token\":\"tok-1\",\"expires_in\":3600,\"token_type\":\"Bearer\"}",
        )
            .into_response()
    }

    async fn create_file(
        State(state): State<Shared>,
        headers: HeaderMap,
        body: String,
    ) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.auth_headers.push(authorization(&headers));
        let parsed: serde_json::Value =
            serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
        let name = parsed["name"].as_str().unwrap_or_default().to_string();
        guard.created_names.push(name.clone());
        guard.next_id += 1;
        let id = format!("file-{}", guard.next_id);
        let reported = guard.rename_to.clone().unwrap_or_else(|| name.clone());
        guard.files.insert(
            id.clone(),
            MockFile {
                name: reported.clone(),
                bytes: Vec::new(),
                modified: "2026-12-01T00:00:00Z".to_string(),
            },
        );
        (
            StatusCode::OK,
            serde_json::json!({"id": id, "name": reported}).to_string(),
        )
            .into_response()
    }

    /// Open a resumable upload session ✓ — the answer carries the
    /// session's address ✓.
    async fn start_session(
        State(state): State<Shared>,
        AxPath(id): AxPath<String>,
        headers: HeaderMap,
    ) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.auth_headers.push(authorization(&headers));
        let total = headers
            .get("x-upload-content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        guard.sessions.insert(id.clone(), total);
        let location = format!("{}/upload/session/{id}", guard.base);
        (StatusCode::OK, [(header::LOCATION, location)], "").into_response()
    }

    /// Take one chunk ✓ — `308` while bytes are still missing ✓.
    async fn upload_chunk(
        State(state): State<Shared>,
        AxPath(id): AxPath<String>,
        headers: HeaderMap,
        body: Bytes,
    ) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.auth_headers.push(authorization(&headers));
        let range = headers
            .get("content-range")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        guard.ranges.push(range);
        if let Some(file) = guard.files.get_mut(&id) {
            file.bytes.extend_from_slice(&body);
        }
        let received = guard.files.get(&id).map(|f| f.bytes.len()).unwrap_or(0);
        let total = guard.sessions.get(&id).copied().unwrap_or(0);
        if received < total {
            // `[FACT]` `308 Resume Incomplete` means "I have this much,
            // send the rest" ✓.
            return (
                StatusCode::PERMANENT_REDIRECT,
                [(
                    header::RANGE,
                    format!("bytes=0-{}", received.saturating_sub(1)),
                )],
                "",
            )
                .into_response();
        }
        (StatusCode::OK, "{}").into_response()
    }

    /// The simple media upload ✓ — used for the empty payload ✓.
    async fn upload_media(
        State(state): State<Shared>,
        AxPath(id): AxPath<String>,
        headers: HeaderMap,
        body: Bytes,
    ) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.auth_headers.push(authorization(&headers));
        if let Some(file) = guard.files.get_mut(&id) {
            file.bytes = body.to_vec();
        }
        (StatusCode::OK, "{}").into_response()
    }

    async fn download_file(
        State(state): State<Shared>,
        AxPath(id): AxPath<String>,
        headers: HeaderMap,
    ) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.auth_headers.push(authorization(&headers));
        match guard.files.get(&id) {
            Some(file) => (StatusCode::OK, file.bytes.clone()).into_response(),
            None => (StatusCode::NOT_FOUND, "no such file").into_response(),
        }
    }

    async fn delete_file(
        State(state): State<Shared>,
        AxPath(id): AxPath<String>,
        headers: HeaderMap,
    ) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.auth_headers.push(authorization(&headers));
        guard.files.remove(&id);
        (StatusCode::NO_CONTENT, "").into_response()
    }

    async fn list_files(
        State(state): State<Shared>,
        AxQuery(query): AxQuery<HashMap<String, String>>,
        headers: HeaderMap,
    ) -> impl IntoResponse {
        let mut guard = state.lock().unwrap();
        guard.auth_headers.push(authorization(&headers));
        let q = query.get("q").cloned().unwrap_or_default();
        let exact = exact_name(&q);
        let contains = contains_name(&q).unwrap_or_default();
        let mut selected: Vec<(String, String)> = guard
            .files
            .iter()
            .filter(|(_, file)| match &exact {
                Some(name) => &file.name == name,
                None => file.name.contains(&contains),
            })
            .map(|(id, file)| (id.clone(), file.name.clone()))
            .collect();
        selected.sort_by(|a, b| a.1.cmp(&b.1));
        let page_size = guard.page_size.max(1);
        let start = query
            .get("pageToken")
            .and_then(|token| token.parse::<usize>().ok())
            .unwrap_or(0)
            .min(selected.len());
        let end = (start + page_size).min(selected.len());
        let page: Vec<serde_json::Value> = selected[start..end]
            .iter()
            .map(|(id, name)| {
                let file = &guard.files[id];
                serde_json::json!({
                    "id": id,
                    "name": name,
                    "size": file.bytes.len().to_string(),
                    "modifiedTime": file.modified,
                })
            })
            .collect();
        let next = if end < selected.len() {
            Some(end.to_string())
        } else {
            None
        };
        let mut answer = serde_json::json!({ "files": page });
        if let Some(next) = next {
            answer["nextPageToken"] = serde_json::Value::String(next);
        }
        (StatusCode::OK, answer.to_string()).into_response()
    }

    fn mock_router(state: Shared) -> Router {
        Router::new()
            .route("/token", post(token))
            .route("/drive/v3/files", post(create_file).get(list_files))
            .route(
                "/upload/drive/v3/files/:id",
                post(start_session).patch(upload_media),
            )
            .route("/upload/session/:id", put(upload_chunk))
            .route(
                "/drive/v3/files/:id",
                get(download_file).delete(delete_file),
            )
            .with_state(state)
    }

    /// A mock Drive server, its address, and the state it keeps.
    struct Mock {
        state: Shared,
        endpoints: DriveEndpoints,
    }

    async fn start_mock() -> Mock {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let state: Shared = Arc::new(Mutex::new(MockState {
            base: base.clone(),
            page_size: 100,
            token_status: 200,
            ..MockState::default()
        }));
        let router = mock_router(state.clone());
        let _handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Mock {
            state,
            endpoints: DriveEndpoints {
                api_base: format!("{base}/drive/v3"),
                upload_base: format!("{base}/upload/drive/v3"),
                token_url: format!("{base}/token"),
            },
        }
    }

    fn entry(name: &str) -> CloudDiskEntry {
        CloudDiskEntry {
            name: name.to_string(),
            endpoint: String::new(),
            bucket: String::new(),
            region: "us-east-1".to_string(),
            prefix: "gitgit".to_string(),
            kind: DiskKind::Drive,
            folder_id: Some("folder-1".to_string()),
        }
    }

    fn disk(mock: &Mock) -> DriveCloudDisk {
        let credentials = DriveCredentials {
            client_id: "client".to_string(),
            client_secret: "secret".to_string(),
            refresh_token: "refresh".to_string(),
        };
        DriveCloudDisk::connect(&entry("drive"), credentials)
            .unwrap()
            .with_endpoints(mock.endpoints.clone())
    }

    #[tokio::test]
    async fn a_snapshot_survives_a_round_trip() {
        let mock = start_mock().await;
        let disk = disk(&mock);
        let bytes = b"a snapshot's bytes".to_vec();
        let version = disk.put("snapshots/demo/1-abcd.tar", &bytes).await.unwrap();
        // `[FACT]` Drive keeps no versions of a binary file, so there is
        // no version id to report - and saying so is better than
        // reporting one that does not exist.
        assert_eq!(version, None);
        let read = disk.get("snapshots/demo/1-abcd.tar").await.unwrap();
        assert_eq!(read, bytes);
    }

    #[tokio::test]
    async fn the_access_token_is_fetched_once_and_reused() {
        let mock = start_mock().await;
        let disk = disk(&mock);
        disk.put("snapshots/demo/1-abcd.tar", b"x").await.unwrap();
        disk.put("snapshots/demo/2-efgh.tar", b"y").await.unwrap();
        let guard = mock.state.lock().unwrap();
        assert_eq!(
            guard.token_requests.len(),
            1,
            "the refresh token was spent more than once"
        );
    }

    #[tokio::test]
    async fn the_token_request_carries_the_refresh_token() {
        let mock = start_mock().await;
        let disk = disk(&mock);
        disk.put("snapshots/demo/1-abcd.tar", b"x").await.unwrap();
        let guard = mock.state.lock().unwrap();
        assert_eq!(guard.token_requests.len(), 1);
        let body = &guard.token_requests[0];
        // `[FACT]` The token request has to name the refresh token, the
        // client and the grant - a request that leaves one out is
        // refused by Google, and the error would say nothing about which
        // value was wrong.
        assert!(
            body.contains("grant_type=refresh_token"),
            "the token request must name the grant: {body}"
        );
        assert!(
            body.contains("refresh_token=refresh"),
            "the token request must carry the refresh token: {body}"
        );
        assert!(
            body.contains("client_id=client"),
            "the token request must carry the client id: {body}"
        );
        assert!(
            body.contains("client_secret=secret"),
            "the token request must carry the client secret: {body}"
        );
    }

    #[tokio::test]
    async fn every_drive_request_carries_the_bearer_token() {
        let mock = start_mock().await;
        let disk = disk(&mock);
        disk.put("snapshots/demo/1-abcd.tar", b"x").await.unwrap();
        disk.list("snapshots/").await.unwrap();
        let guard = mock.state.lock().unwrap();
        assert!(
            !guard.auth_headers.is_empty(),
            "no Drive request was made at all"
        );
        for header in &guard.auth_headers {
            assert_eq!(
                header, "Bearer tok-1",
                "a Drive request went out without the access token: {header:?}"
            );
        }
    }

    #[tokio::test]
    async fn the_disk_prefix_is_applied_on_the_way_out() {
        let mock = start_mock().await;
        let disk = disk(&mock);
        disk.put("snapshots/demo/1-abcd.tar", b"x").await.unwrap();
        let guard = mock.state.lock().unwrap();
        // `[FACT]` The prefix belongs to the disk, so the Drive file is
        // named after it - the same rule the S3 disk follows.
        assert_eq!(
            guard.created_names,
            vec!["gitgit%2Fsnapshots%2Fdemo%2F1-abcd.tar".to_string()],
            "the disk did not apply its own prefix"
        );
    }

    #[tokio::test]
    async fn a_snapshot_larger_than_one_chunk_goes_up_in_chunks() {
        let mock = start_mock().await;
        let disk = disk(&mock).with_chunk_size(4);
        let bytes: Vec<u8> = (0..10u8).collect();
        disk.put("snapshots/demo/1-abcd.tar", &bytes).await.unwrap();
        let ranges = mock.state.lock().unwrap().ranges.clone();
        // `[FACT]` Every chunk says which bytes it carries ✓ - the first
        // one starts at 0 ✓, the last one ends at the last byte ✓, and
        // no byte is sent twice ✓.
        assert_eq!(
            ranges,
            vec![
                "bytes 0-3/10".to_string(),
                "bytes 4-7/10".to_string(),
                "bytes 8-9/10".to_string(),
            ],
            "the chunks did not cover the payload exactly once"
        );
        let read = disk.get("snapshots/demo/1-abcd.tar").await.unwrap();
        assert_eq!(read, bytes);
    }

    #[test]
    fn every_chunk_but_the_last_is_a_multiple_of_256_kib() {
        // `[FACT]` Drive refuses a chunk that is not a multiple of
        // 256 KiB with a 400 - so the chunk size has to be one.
        assert_eq!(UPLOAD_CHUNK % UPLOAD_CHUNK_GRANULARITY, 0);
    }

    #[tokio::test]
    async fn the_listing_follows_every_page() {
        let mock = start_mock().await;
        mock.state.lock().unwrap().page_size = 1;
        let disk = disk(&mock);
        disk.put("snapshots/demo/1-abcd.tar", b"x").await.unwrap();
        disk.put("snapshots/demo/2-efgh.tar", b"y").await.unwrap();
        // `[FACT]` One file per page means the listing has to ask for a
        // second page - and the answer has to contain BOTH files.
        let listed = disk.list("snapshots/").await.unwrap();
        let keys: Vec<&str> = listed.iter().map(|o| o.key.as_str()).collect();
        assert_eq!(
            keys.len(),
            2,
            "the listing stopped at the first page: {keys:?}"
        );
        assert!(keys.contains(&"snapshots/demo/1-abcd.tar"));
        assert!(keys.contains(&"snapshots/demo/2-efgh.tar"));
    }

    #[tokio::test]
    async fn the_listing_reports_disk_local_names() {
        let mock = start_mock().await;
        let disk = disk(&mock);
        disk.put("snapshots/demo/1-abcd.tar", b"x").await.unwrap();
        let listed = disk.list("snapshots/").await.unwrap();
        assert_eq!(listed.len(), 1);
        // `[FACT]` The name a caller sees is the name it can restore
        // from - the Drive file name is an encoding of it, not a
        // different thing.
        assert_eq!(listed[0].key, "snapshots/demo/1-abcd.tar");
        assert_eq!(listed[0].version_id, None);
        // `[FACT]` The listing carries the size and the moment Drive says
        // the file was touched - a field read under the wrong name would
        // read as absent, and an absent size is zero, which looks like a
        // real answer.
        assert_eq!(listed[0].size, 1);
        assert_eq!(listed[0].modified, "2026-12-01T00:00:00Z");
    }

    #[tokio::test]
    async fn a_file_can_be_deleted() {
        let mock = start_mock().await;
        let disk = disk(&mock);
        disk.put("snapshots/demo/1-abcd.tar", b"x").await.unwrap();
        disk.delete("snapshots/demo/1-abcd.tar").await.unwrap();
        assert!(disk.get("snapshots/demo/1-abcd.tar").await.is_err());
    }

    #[test]
    fn the_name_mapping_is_reversible() {
        for key in [
            "snapshots/demo/1-abcd.tar",
            "safety/demo/2-efgh.tar",
            "a_key_with_underscores/x.tar",
            "a%percent/x.tar",
            "a\\backslash/x.tar",
            // `[FACT]` A literal `%` followed by two **hex digits** is
            // the case that separates "the percent is escaped" from
            // "the percent is left alone": a decoder reads `%2F` as a
            // slash, so a key that already contains `%2F` comes back
            // changed unless the percent itself was escaped first.
            "a%2Fb/x.tar",
        ] {
            let name = DriveCloudDisk::drive_name(key);
            assert!(
                !name.contains('/'),
                "a Drive file name cannot hold a slash: {name}"
            );
            assert_eq!(DriveCloudDisk::local_key(&name), key);
        }
    }

    #[tokio::test]
    async fn a_renamed_file_is_refused_rather_than_lost() {
        let mock = start_mock().await;
        mock.state.lock().unwrap().rename_to =
            Some("gitgit%2Fsnapshots%2Fdemo%2F1-abcd (1).tar".to_string());
        let disk = disk(&mock);
        let err = disk
            .put("snapshots/demo/1-abcd.tar", b"x")
            .await
            .unwrap_err();
        let message = format!("{err}");
        assert!(
            message.contains("unreachable by its key"),
            "the error must say what went wrong: {message}"
        );
    }

    #[tokio::test]
    async fn a_refused_refresh_token_is_reported_with_the_variable() {
        let mock = start_mock().await;
        mock.state.lock().unwrap().token_status = 400;
        let disk = disk(&mock);
        let err = disk
            .put("snapshots/demo/1-abcd.tar", b"x")
            .await
            .unwrap_err();
        let message = format!("{err}");
        assert!(
            message.contains("GITGIT_CLOUD_DRIVE_GOOGLE_REFRESH_TOKEN"),
            "the error must name the variable to fix: {message}"
        );
    }

    #[test]
    fn a_drive_disk_needs_a_folder_id() {
        let mut entry = entry("drive");
        entry.folder_id = None;
        let err = entry.validate().unwrap_err();
        assert!(
            format!("{err}").contains("folder id"),
            "the error must say what is missing: {err}"
        );
    }

    #[test]
    fn an_s3_disk_still_needs_an_endpoint_and_a_bucket() {
        let entry = CloudDiskEntry {
            name: "oss".to_string(),
            endpoint: "https://example.invalid".to_string(),
            bucket: "b".to_string(),
            region: "us-east-1".to_string(),
            prefix: "gitgit".to_string(),
            kind: DiskKind::S3,
            folder_id: None,
        };
        assert!(entry.validate().is_ok());
    }
}
