pub use omdb_platform::version::{base_version, is_newer_version, normalize_version, parse_version};

use serde::{Deserialize, Serialize};

const GITHUB_LATEST_RELEASE_API_URL: &str = "https://api.github.com/repos/Cenuon/omdb/releases/latest";
const GITHUB_RELEASES_LIST_API_URL: &str = "https://api.github.com/repos/Cenuon/omdb/releases?per_page=20";
const GITHUB_LATEST_RELEASE_REDIRECT_URL: &str = "https://github.com/Cenuon/omdb/releases/latest";
const GITHUB_RELEASE_TAG_URL_PREFIX: &str = "https://github.com/Cenuon/omdb/releases/tag/";

fn default_promoted() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct TauriRelease {
    pub version: String,
    #[serde(default)]
    pub channel: UpdateChannel,
    #[serde(default)]
    pub release_tag: Option<String>,
    #[serde(default = "default_promoted")]
    pub is_promoted: bool,
    /// Beta build version this stable release was promoted from. A promoted
    /// build is not rebuilt, so the installed binary still carries it.
    #[serde(default)]
    pub promoted_from: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub jdbc_plugin: Option<JdbcPluginLatest>,
    #[serde(skip)]
    pub github: Option<GithubReleaseMetadata>,
    // 英文 release notes，由 R2 latest-en.json 填充（latest.json 不含此字段）。
    // 仅当用户界面非中文时拉取，build_update_info 优先用它作为 release_notes。
    #[serde(skip)]
    pub notes_en: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JdbcPluginLatest {
    pub version: String,
    pub protocol_version: u32,
    pub url: String,
}

#[derive(Debug, Deserialize)]
pub struct GithubReleaseMetadata {
    pub name: Option<String>,
    pub html_url: Option<String>,
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub portable_mode: bool,
    pub manual_update_only: bool,
    pub release_name: String,
    pub release_url: String,
    pub release_notes: String,
    pub channel: UpdateChannel,
    pub release_tag: String,
    pub is_promoted: bool,
    pub promoted_from: Option<String>,
}

pub async fn fetch_latest_release(locale: &str, source: crate::DownloadSource) -> Result<TauriRelease, String> {
    fetch_latest_release_for_channel(locale, source, UpdateChannel::Stable).await
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubReleaseResponse {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    #[allow(dead_code)]
    prerelease: bool,
}

pub async fn fetch_latest_release_for_channel(
    locale: &str,
    _source: crate::DownloadSource,
    channel: UpdateChannel,
) -> Result<TauriRelease, String> {
    let client = build_update_http_client()?;

    match channel {
        UpdateChannel::Stable => match fetch_github_latest_release(&client).await {
            Ok(gh) if !gh.draft && is_version_tag(&gh.tag_name) => {
                Ok(tauri_release_from_github(gh, UpdateChannel::Stable, locale))
            }
            Ok(gh) => fetch_github_latest_redirect(&client, UpdateChannel::Stable)
                .await
                .map_err(|redirect_err| format!("Failed to check updates: invalid latest tag {}; {redirect_err}", gh.tag_name)),
            Err(api_err) => fetch_github_latest_redirect(&client, UpdateChannel::Stable)
                .await
                .map_err(|redirect_err| format!("Failed to check updates: {api_err}; {redirect_err}")),
        },
        UpdateChannel::Beta => match fetch_github_releases_list(&client).await {
            Ok(releases) => {
                if let Some(selected) = select_github_release(&releases) {
                    Ok(tauri_release_from_github(selected.clone(), UpdateChannel::Beta, locale))
                } else {
                    fetch_github_latest_redirect(&client, UpdateChannel::Beta)
                        .await
                        .map_err(|redirect_err| format!("Failed to check updates: no valid release found; {redirect_err}"))
                }
            }
            Err(api_err) => fetch_github_latest_redirect(&client, UpdateChannel::Beta)
                .await
                .map_err(|redirect_err| format!("Failed to check updates: {api_err}; {redirect_err}")),
        },
    }
}

async fn fetch_github_latest_release(client: &reqwest::Client) -> Result<GithubReleaseResponse, String> {
    client
        .get(GITHUB_LATEST_RELEASE_API_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(reqwest::header::USER_AGENT, "omdb-update-checker")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("{GITHUB_LATEST_RELEASE_API_URL}: {e}"))?
        .json::<GithubReleaseResponse>()
        .await
        .map_err(|e| format!("Failed to parse GitHub release response: {e}"))
}

async fn fetch_github_releases_list(client: &reqwest::Client) -> Result<Vec<GithubReleaseResponse>, String> {
    client
        .get(GITHUB_RELEASES_LIST_API_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(reqwest::header::USER_AGENT, "omdb-update-checker")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("{GITHUB_RELEASES_LIST_API_URL}: {e}"))?
        .json::<Vec<GithubReleaseResponse>>()
        .await
        .map_err(|e| format!("Failed to parse GitHub releases response: {e}"))
}

async fn fetch_github_latest_redirect(
    client: &reqwest::Client,
    channel: UpdateChannel,
) -> Result<TauriRelease, String> {
    let resp = client
        .get(GITHUB_LATEST_RELEASE_REDIRECT_URL)
        .header(reqwest::header::USER_AGENT, "omdb-update-checker")
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("{GITHUB_LATEST_RELEASE_REDIRECT_URL}: {e}"))?;
    let final_url = resp.url().as_str().to_string();
    let tag = tag_from_release_redirect_url(&final_url)
        .ok_or_else(|| format!("Unexpected release redirect URL: {final_url}"))?;
    Ok(tauri_release_from_github(
        GithubReleaseResponse {
            tag_name: tag.clone(),
            name: None,
            html_url: Some(format!("{GITHUB_RELEASE_TAG_URL_PREFIX}{tag}")),
            body: None,
            draft: false,
            prerelease: false,
        },
        channel,
        "",
    ))
}

fn is_version_tag(tag: &str) -> bool {
    let normalized = normalize_version(tag);
    if normalized.is_empty() {
        return false;
    }
    let mut parts = normalized.split('.');
    let Some(major) = parts.next() else {
        return false;
    };
    let Some(minor_and_rest) = parts.next() else {
        return false;
    };
    !major.is_empty()
        && major.bytes().all(|byte| byte.is_ascii_digit())
        && minor_and_rest.bytes().next().is_some_and(|byte| byte.is_ascii_digit())
}

fn tag_from_release_redirect_url(url: &str) -> Option<String> {
    let (_, after) = url.split_once("/releases/tag/")?;
    let without_query = after.split(['?', '#']).next().unwrap_or(after);
    let tag = without_query.trim_end_matches('/');
    if tag.is_empty() || tag.contains('/') || !is_version_tag(tag) {
        return None;
    }
    Some(tag.to_string())
}

fn select_github_release(releases: &[GithubReleaseResponse]) -> Option<&GithubReleaseResponse> {
    let mut best: Option<&GithubReleaseResponse> = None;
    for candidate in releases {
        if candidate.draft || !is_version_tag(&candidate.tag_name) {
            continue;
        }
        match best {
            None => best = Some(candidate),
            Some(current) => {
                if is_newer_version(&candidate.tag_name, &current.tag_name) {
                    best = Some(candidate);
                }
            }
        }
    }
    best
}

fn extract_localized_release_notes(body: &str, locale: &str) -> String {
    let has_en = body.lines().any(|line| line.trim() == "### English");
    let has_zh = body.lines().any(|line| line.trim() == "### 中文");
    if !has_en || !has_zh {
        return body.trim().to_string();
    }
    let target_heading = if is_chinese_locale(locale) {
        "### 中文"
    } else {
        "### English"
    };
    let mut in_section = false;
    let mut collected = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if !in_section {
            if trimmed == target_heading {
                in_section = true;
            }
            continue;
        }
        if trimmed.starts_with("### ") || trimmed.starts_with("## ") || trimmed.starts_with("**Full Changelog**:") {
            break;
        }
        collected.push(line);
    }
    collected.join("\n").trim().to_string()
}

fn tauri_release_from_github(gh: GithubReleaseResponse, channel: UpdateChannel, locale: &str) -> TauriRelease {
    let tag = gh.tag_name.trim().to_string();
    let version = normalize_version(&tag);
    let html_url = non_empty(gh.html_url.as_deref())
        .map(ToOwned::to_owned)
        .or_else(|| Some(format!("{GITHUB_RELEASE_TAG_URL_PREFIX}{tag}")));
    let body = non_empty(gh.body.as_deref())
        .map(|text| extract_localized_release_notes(text, locale));
    TauriRelease {
        version,
        channel,
        release_tag: Some(tag),
        is_promoted: false,
        promoted_from: None,
        notes: None,
        jdbc_plugin: None,
        github: Some(GithubReleaseMetadata {
            name: non_empty(gh.name.as_deref()).map(ToOwned::to_owned),
            html_url,
            body,
        }),
        notes_en: None,
    }
}

fn is_chinese_locale(locale: &str) -> bool {
    locale == "zh-CN" || locale == "zh-TW"
}

fn build_update_http_client() -> Result<reqwest::Client, String> {
    omdb_platform::download::with_system_proxy(
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent("omdb-update-checker"),
    )
    .map_err(|e| format!("Failed to create HTTP client: {e}"))?
    .build()
    .map_err(|e| format!("Failed to create HTTP client: {e}"))
}

pub use omdb_platform::proxy::system_proxy_url;

pub fn build_update_info(release: TauriRelease, current_version: &str) -> UpdateInfo {
    let latest_version = normalize_version(&release.version);
    let update_available = is_channel_update_available(release.channel, &latest_version, current_version)
        && stable_release_advances_installed_build(&release, current_version);
    let github = release.github.as_ref();
    let release_notes = non_empty(release.notes_en.as_deref())
        .map(ToOwned::to_owned)
        .or_else(|| canonical_release_notes(release.notes.as_deref()))
        .or_else(|| github.and_then(|metadata| non_empty(metadata.body.as_deref())).map(ToOwned::to_owned))
        .unwrap_or_default();
    let release_name = github
        .and_then(|metadata| non_empty(metadata.name.as_deref()))
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Omdb v{latest_version}"));
    let release_tag = release.release_tag.unwrap_or_else(|| format!("desktop-v{latest_version}"));
    let release_url = github
        .and_then(|metadata| non_empty(metadata.html_url.as_deref()))
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("{GITHUB_RELEASE_TAG_URL_PREFIX}{release_tag}"));
    UpdateInfo {
        update_available,
        portable_mode: false,
        manual_update_only: false,
        current_version: current_version.to_string(),
        release_name,
        release_url,
        release_notes,
        latest_version,
        channel: release.channel,
        release_tag,
        is_promoted: release.is_promoted,
        promoted_from: release.promoted_from,
    }
}

/// Whether downloading this stable release would actually move the user forward.
///
/// A promoted stable release is not rebuilt, so the installed binary keeps the
/// beta version it was published with while the stable manifest exposes the base
/// version. Downloading it is a no-op for that build and a downgrade for a
/// *later* beta of the same base. Someone running an older beta build still
/// needs the stable download (#15341), so the comparison is by version, not by
/// base version.
fn stable_release_advances_installed_build(release: &TauriRelease, current_version: &str) -> bool {
    if !release.is_promoted || release.channel != UpdateChannel::Stable {
        return true;
    }
    let Some(shipped) = shipped_beta_build(release) else {
        return true;
    };
    is_newer_version(&shipped, &normalize_version(current_version))
}

/// The prerelease build a promoted stable manifest says it ships.
///
/// Modern manifests name it in `promoted_from`; before a promotion moved to the
/// stable tag the beta tag sat in `release_tag` while `version` carried the base
/// version. Entries that belong to another base version cannot describe this
/// release — `release_tag_for_version` in `src-tauri` rejects that shape when it
/// creates tags — so they are ignored instead of suppressing an update. That
/// also means a manifest whose `version` moved to the next base while
/// `promoted_from` still names the previous one is treated as a fresh artifact:
/// re-offering it is the safe direction, and the alternative would hide a real
/// update behind a stale field.
fn shipped_beta_build(release: &TauriRelease) -> Option<String> {
    let advertised_base = base_version(&release.version);
    [release.promoted_from.as_deref(), release.release_tag.as_deref()]
        .into_iter()
        .flatten()
        .map(normalize_version)
        .find(|candidate| {
            !candidate.is_empty() && candidate.contains('-') && base_version(candidate) == advertised_base
        })
}

/// Whether `latest_version` is worth offering on `channel` compared to `current_version`.
///
/// This is pure channel arithmetic, so the Tauri updater's version comparator
/// can call it with nothing but two version strings. Suppressing the build that
/// a promoted stable release already ships needs `promoted_from`, so it lives in
/// [`build_update_info`]; that is also the gate the UI reads before it offers a
/// download. Ranking a base release above its own prerelease therefore stays
/// true here - a user on a *different* beta build of the same base version must
/// still get the stable build (#15341).
pub fn is_channel_update_available(channel: UpdateChannel, latest_version: &str, current_version: &str) -> bool {
    if is_newer_version(latest_version, current_version) {
        return true;
    }
    if matches!(channel, UpdateChannel::Beta) {
        // SemVer ranks `0.6.60-beta.N` below `0.6.60`. A user who explicitly
        // opts into beta must still be able to move from the stable build of
        // that base version to its beta builds.
        let latest = normalize_version(latest_version);
        let current = normalize_version(current_version);
        let latest_base = latest.split(['-', '+']).next().unwrap_or_default();
        let current_base = current.split(['-', '+']).next().unwrap_or_default();
        return latest.contains('-') && latest_base == current_base && !current.contains('-');
    }
    false
}

fn canonical_release_notes(notes: Option<&str>) -> Option<String> {
    let notes = non_empty(notes)?;
    // Tauri's generated updater notes are a transport fallback, not the curated release notes.
    if notes.starts_with("## What's Changed") || notes == "See the assets below to download and install." {
        return None;
    }
    Some(notes.to_owned())
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(value)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{
        build_update_info, extract_localized_release_notes, select_github_release, tag_from_release_redirect_url,
        tauri_release_from_github, GithubReleaseMetadata, GithubReleaseResponse, TauriRelease, UpdateChannel,
        GITHUB_LATEST_RELEASE_API_URL, GITHUB_LATEST_RELEASE_REDIRECT_URL, GITHUB_RELEASES_LIST_API_URL,
        GITHUB_RELEASE_TAG_URL_PREFIX,
    };

    #[test]
    fn parses_jdbc_plugin_metadata_from_latest_json() {
        let release: TauriRelease = serde_json::from_str(
            r#"{
              "version": "0.5.12",
              "jdbc_plugin": {
                "version": "0.1.3",
                "protocol_version": 1,
                "url": "https://github.com/Cenuon/omdb/releases/latest/download/omdb-jdbc-plugin-latest.zip"
              },
              "platforms": {}
            }"#,
        )
        .unwrap();

        let jdbc = release.jdbc_plugin.unwrap();

        assert_eq!(jdbc.version, "0.1.3");
        assert_eq!(jdbc.protocol_version, 1);
        assert_eq!(jdbc.url, "https://github.com/Cenuon/omdb/releases/latest/download/omdb-jdbc-plugin-latest.zip");
        assert_eq!(release.channel, UpdateChannel::Stable);
        assert!(release.is_promoted);
    }

    #[test]
    fn promoted_from_is_read_from_the_manifest_and_exposed_in_update_info() {
        let promoted: TauriRelease = serde_json::from_str(
            r#"{
              "version": "0.6.60",
              "channel": "stable",
              "release_tag": "v0.6.60",
              "is_promoted": true,
              "promoted_from": "0.6.60-beta.20261028.1",
              "platforms": {}
            }"#,
        )
        .unwrap();
        assert_eq!(
            build_update_info(promoted, "0.6.60-beta.20261028.1").promoted_from.as_deref(),
            Some("0.6.60-beta.20261028.1")
        );

        // Manifests written before promotions recorded their source stay valid.
        let legacy: TauriRelease = serde_json::from_str(r#"{ "version": "0.6.59", "platforms": {} }"#).unwrap();
        assert_eq!(build_update_info(legacy, "0.6.59").promoted_from, None);
    }

    #[test]
    fn update_info_prefers_github_release_metadata() {
        let release = TauriRelease {
            version: "0.5.3".to_string(),
            channel: UpdateChannel::Stable,
            release_tag: None,
            is_promoted: false,
            promoted_from: None,
            notes: Some("See the assets below to download and install.".to_string()),
            jdbc_plugin: None,
            github: Some(GithubReleaseMetadata {
                name: Some("Omdb v0.5.3".to_string()),
                html_url: Some("https://github.com/Cenuon/omdb/releases/tag/v0.5.3".to_string()),
                body: Some("### 新功能\n\n真实发布说明".to_string()),
            }),
            notes_en: None,
        };

        let info = build_update_info(release, "0.5.2");

        assert_eq!(info.release_name, "Omdb v0.5.3");
        assert_eq!(info.release_url, "https://github.com/Cenuon/omdb/releases/tag/v0.5.3");
        assert_eq!(info.release_notes, "### 新功能\n\n真实发布说明");
        assert!(!info.portable_mode);
    }

    #[test]
    fn update_info_prefers_english_notes_when_present() {
        // 非中文界面用户：notes_en 命中时优先于 GitHub 中文 body，应用内更新提示展示英文
        let release = TauriRelease {
            version: "0.5.3".to_string(),
            channel: UpdateChannel::Stable,
            release_tag: None,
            is_promoted: false,
            promoted_from: None,
            notes: Some("See the assets below to download and install.".to_string()),
            jdbc_plugin: None,
            github: Some(GithubReleaseMetadata {
                name: Some("Omdb v0.5.3".to_string()),
                html_url: Some("https://github.com/Cenuon/omdb/releases/tag/v0.5.3".to_string()),
                body: Some("### 新功能\n\n真实发布说明".to_string()),
            }),
            notes_en: Some("### New Features\n\nReal release notes".to_string()),
        };

        let info = build_update_info(release, "0.5.2");

        assert_eq!(info.release_notes, "### New Features\n\nReal release notes");
    }

    #[test]
    fn update_info_ignores_generated_notes_when_curated_notes_are_unavailable() {
        let release = TauriRelease {
            version: "0.5.3".to_string(),
            channel: UpdateChannel::Stable,
            release_tag: None,
            is_promoted: false,
            promoted_from: None,
            notes: Some("## What's Changed\n* generated item".to_string()),
            jdbc_plugin: None,
            github: None,
            notes_en: None,
        };

        let info = build_update_info(release, "0.5.2");

        assert_eq!(info.release_notes, "");
    }

    #[test]
    fn beta_release_url_uses_the_prerelease_tag_without_github_metadata() {
        let release = TauriRelease {
            version: "0.6.60-beta.20261028.1".to_string(),
            channel: UpdateChannel::Beta,
            release_tag: Some("v0.6.60-beta.20261028.1".to_string()),
            is_promoted: false,
            promoted_from: None,
            notes: None,
            jdbc_plugin: None,
            github: None,
            notes_en: None,
        };

        let info = build_update_info(release, "0.6.59");

        assert_eq!(info.release_url, "https://github.com/Cenuon/omdb/releases/tag/v0.6.60-beta.20261028.1");
    }

    #[test]
    fn stable_channel_does_not_reoffer_the_promoted_beta_build() {
        let release = TauriRelease {
            version: "0.6.60".to_string(),
            channel: UpdateChannel::Stable,
            release_tag: Some("v0.6.60-beta.20261028.1".to_string()),
            is_promoted: true,
            promoted_from: None,
            notes: None,
            jdbc_plugin: None,
            github: None,
            notes_en: None,
        };

        let info = build_update_info(release, "0.6.60-beta.20261028.1");

        assert!(!info.update_available);
    }

    #[test]
    fn stable_channel_reoffers_the_release_to_a_different_beta_build_of_the_same_base() {
        // #15341: the user runs 0.6.72-beta.20261119.1 while the stable release
        // was promoted from 0.6.72-beta.20261119.2. Their build is not the
        // shipped artifact, so "no update" is wrong.
        let promoted_release = |promoted_from: Option<&str>| TauriRelease {
            version: "0.6.72".to_string(),
            channel: UpdateChannel::Stable,
            release_tag: Some("v0.6.72".to_string()),
            is_promoted: true,
            promoted_from: promoted_from.map(ToOwned::to_owned),
            notes: None,
            jdbc_plugin: None,
            github: None,
            notes_en: None,
        };

        assert!(
            build_update_info(promoted_release(Some("0.6.72-beta.20261119.2")), "0.6.72-beta.20261119.1")
                .update_available
        );
        assert!(build_update_info(promoted_release(None), "0.6.72-beta.20261119.1").update_available);
        assert!(build_update_info(promoted_release(Some("0.6.72-beta.20261119.2")), "0.6.71").update_available);
        // The promoted build itself already is the stable artifact.
        assert!(
            !build_update_info(promoted_release(Some("0.6.72-beta.20261119.2")), "0.6.72-beta.20261119.2")
                .update_available
        );
        assert!(
            !build_update_info(promoted_release(Some("v0.6.72-beta.20261119.2")), "0.6.72-beta.20261119.2")
                .update_available
        );
        // A later beta of the same base must not be "updated" down to the
        // promoted build, and build metadata is not a different build.
        assert!(
            !build_update_info(promoted_release(Some("0.6.72-beta.20261119.2")), "0.6.72-beta.20261120.1")
                .update_available
        );
        assert!(
            !build_update_info(promoted_release(Some("0.6.72-beta.20261119.2")), "0.6.72-beta.20261119.2+local.7")
                .update_available
        );
        // An empty `promoted_from` names no build, so the base release is offered.
        assert!(build_update_info(promoted_release(Some("")), "0.6.72-beta.20261119.1").update_available);
    }

    #[test]
    fn a_release_tag_from_another_base_does_not_suppress_the_update() {
        // #15341 review: a lagging/incorrect tag must not hide a newer stable
        // release from the build that tag happens to name.
        let release = TauriRelease {
            version: "0.6.73".to_string(),
            channel: UpdateChannel::Stable,
            release_tag: Some("v0.6.72-beta.20261119.2".to_string()),
            is_promoted: true,
            promoted_from: None,
            notes: None,
            jdbc_plugin: None,
            github: None,
            notes_en: None,
        };

        assert!(build_update_info(release, "0.6.72-beta.20261119.2").update_available);
    }

    #[test]
    fn an_unpromoted_stable_release_still_updates_beta_builds_of_its_base() {
        let release = TauriRelease {
            version: "0.6.72".to_string(),
            channel: UpdateChannel::Stable,
            release_tag: Some("v0.6.72".to_string()),
            is_promoted: false,
            promoted_from: None,
            notes: None,
            jdbc_plugin: None,
            github: None,
            notes_en: None,
        };

        assert!(build_update_info(release, "0.6.72-beta.20261119.1").update_available);
    }

    #[test]
    fn beta_channel_offers_same_base_prerelease_from_stable_build() {
        assert!(super::is_channel_update_available(UpdateChannel::Beta, "0.6.60-beta.20261028.1", "0.6.60"));
        assert!(super::is_channel_update_available(
            UpdateChannel::Beta,
            "0.6.60-beta.20261028.2",
            "0.6.60-beta.20261028.1"
        ));
        // Channel arithmetic ranks the base release above its prerelease; the
        // promoted-build suppression belongs to build_update_info, which knows
        // which build the release actually ships.
        assert!(super::is_channel_update_available(UpdateChannel::Stable, "0.6.60", "0.6.60-beta.20261028.1"));
        assert!(!super::is_channel_update_available(UpdateChannel::Stable, "0.6.60", "0.6.60"));
    }

    #[test]
    fn update_urls_point_to_cenuon_omdb() {
        for url in [
            GITHUB_LATEST_RELEASE_API_URL,
            GITHUB_RELEASES_LIST_API_URL,
            GITHUB_LATEST_RELEASE_REDIRECT_URL,
            GITHUB_RELEASE_TAG_URL_PREFIX,
        ] {
            assert!(url.contains("Cenuon/omdb"), "expected Cenuon/omdb in {url}");
            assert!(!url.contains("t8y2/dbx"), "unexpected t8y2/dbx in {url}");
        }
    }

    #[test]
    fn github_desktop_release_maps_to_update_info() {
        let gh = GithubReleaseResponse {
            tag_name: "desktop-v0.1.18".to_string(),
            name: Some("desktop-v0.1.18".to_string()),
            html_url: None,
            body: Some("### English\n\n- Added feature\n\n### 中文\n\n- 新增功能\n".to_string()),
            draft: false,
            prerelease: false,
        };
        let release = tauri_release_from_github(gh, UpdateChannel::Stable, "zh-CN");
        let same_version = build_update_info(
            TauriRelease {
                version: release.version.clone(),
                channel: release.channel,
                release_tag: release.release_tag.clone(),
                is_promoted: release.is_promoted,
                promoted_from: release.promoted_from.clone(),
                notes: release.notes.clone(),
                jdbc_plugin: release.jdbc_plugin.clone(),
                github: release.github.as_ref().map(|g| GithubReleaseMetadata {
                    name: g.name.clone(),
                    html_url: g.html_url.clone(),
                    body: g.body.clone(),
                }),
                notes_en: release.notes_en.clone(),
            },
            "0.1.18",
        );
        assert_eq!(same_version.latest_version, "0.1.18");
        assert_eq!(same_version.release_tag, "desktop-v0.1.18");
        assert_eq!(same_version.release_url, "https://github.com/Cenuon/omdb/releases/tag/desktop-v0.1.18");
        assert!(!same_version.update_available);
        assert_eq!(same_version.release_notes, "- 新增功能");

        let older_version = build_update_info(release, "0.1.17");
        assert!(older_version.update_available);
        assert_eq!(older_version.release_url, "https://github.com/Cenuon/omdb/releases/tag/desktop-v0.1.18");
    }

    #[test]
    fn extracts_tag_from_redirect_url() {
        assert_eq!(
            tag_from_release_redirect_url("https://github.com/Cenuon/omdb/releases/tag/desktop-v0.1.18").as_deref(),
            Some("desktop-v0.1.18")
        );
        assert_eq!(
            tag_from_release_redirect_url("https://github.com/Cenuon/omdb/releases/tag/desktop-v0.1.18/?ref=latest#top")
                .as_deref(),
            Some("desktop-v0.1.18")
        );
        assert_eq!(tag_from_release_redirect_url("https://github.com/Cenuon/omdb/releases"), None);
        assert_eq!(tag_from_release_redirect_url("https://github.com/Cenuon/omdb/releases/tag/agents-latest"), None);
    }

    #[test]
    fn select_github_release_picks_highest_non_draft_version() {
        let make = |tag: &str, draft: bool, prerelease: bool| GithubReleaseResponse {
            tag_name: tag.to_string(),
            name: None,
            html_url: None,
            body: None,
            draft,
            prerelease,
        };
        let list = vec![
            make("desktop-v0.1.19-beta.1", true, true),
            make("agents-latest", false, false),
            make("desktop-v0.1.18", false, false),
            make("desktop-v0.1.19-beta.1", false, true),
        ];
        assert_eq!(select_github_release(&list).map(|r| r.tag_name.as_str()), Some("desktop-v0.1.19-beta.1"));

        let stable_vs_beta = vec![
            make("desktop-v0.1.18-beta.1", false, true),
            make("desktop-v0.1.18", false, false),
        ];
        assert_eq!(select_github_release(&stable_vs_beta).map(|r| r.tag_name.as_str()), Some("desktop-v0.1.18"));
    }

    #[test]
    fn extracts_localized_release_notes_from_bilingual_body() {
        let body = "### English\n\n#### Added\n\n- En item\n\n### 中文\n\n#### 新增\n\n- 中文条目\n\n**Full Changelog**: https://github.com/Cenuon/omdb/compare/desktop-v0.1.17...desktop-v0.1.18\n";
        assert_eq!(extract_localized_release_notes(body, "zh-CN"), "#### 新增\n\n- 中文条目");
        assert_eq!(extract_localized_release_notes(body, "en-US"), "#### Added\n\n- En item");

        let plain = "Plain release notes\nLine 2\n";
        assert_eq!(extract_localized_release_notes(plain, "zh-CN"), "Plain release notes\nLine 2");
    }
}
