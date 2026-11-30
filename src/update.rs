//! The update check at start: is there a newer release of Scriber on GitHub than this build? It
//! reads the latest release (one small request, no personal data) and never downloads or installs
//! anything; the person gets a link.

use crate::library::sources::Http;

/// The latest published release (drafts and pre-releases are not "latest" on GitHub).
pub const LATEST: &str = "https://api.github.com/repos/ExeQue/scriber/releases/latest";

/// A newer release.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// e.g. "0.6.0"
    pub version: String,
    /// Its page, with the downloads and what changed.
    pub url: String,
}

/// "v1.2.3" or "1.2.3" (a "-beta" or "+build" tail is ignored) as numbers.
fn parse(v: &str) -> Option<[u64; 3]> {
    let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let out = [parts.next()??, parts.next().flatten().unwrap_or(0), parts.next().flatten().unwrap_or(0)];
    Some(out)
}

/// Whether `latest` is a newer version than `current`.
pub fn newer(current: &str, latest: &str) -> bool {
    matches!((parse(current), parse(latest)), (Some(c), Some(l)) if l > c)
}

/// The latest release when it is newer than this build; None when this one is up to date.
pub fn check(http: &dyn Http) -> Result<Option<Release>, String> {
    let r = http.get(LATEST, "application/vnd.github+json", "", 1 << 20)?;
    if r.status != 200 {
        return Err(format!("GitHub answered {}", r.status));
    }
    let v: serde_json::Value = serde_json::from_slice(&r.body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("no tag_name in the release")?;
    let url = v["html_url"].as_str().unwrap_or("https://github.com/ExeQue/scriber/releases/latest");
    Ok(newer(env!("CARGO_PKG_VERSION"), tag).then(|| Release { version: tag.trim_start_matches('v').to_string(), url: url.to_string() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::sources::Reply;

    struct Fake(u16, String);

    impl Http for Fake {
        fn get(&self, url: &str, _: &str, _: &str, _: u64) -> Result<Reply, String> {
            assert_eq!(url, LATEST);
            Ok(Reply { status: self.0, body: self.1.clone().into_bytes(), etag: String::new() })
        }
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(newer("0.5.0", "v0.5.1") && newer("0.5.0", "0.10.0") && newer("0.9.9", "v1.0"));
        assert!(!newer("0.5.0", "v0.5.0") && !newer("0.10.0", "0.9.0") && !newer("0.5.0", "v0.4.9-beta.1"));
        assert!(!newer("0.5.0", "nightly"), "not a version: no update");
    }

    #[test]
    fn a_newer_release_is_reported_with_its_page() {
        let r = check(&Fake(200, r#"{"tag_name": "v999.0.0", "html_url": "https://github.com/ExeQue/scriber/releases/tag/v999.0.0"}"#.into())).unwrap();
        assert_eq!(r, Some(Release { version: "999.0.0".into(), url: "https://github.com/ExeQue/scriber/releases/tag/v999.0.0".into() }));
        assert_eq!(check(&Fake(200, format!(r#"{{"tag_name": "v{}"}}"#, env!("CARGO_PKG_VERSION")))).unwrap(), None, "up to date");
        assert!(check(&Fake(404, "{}".into())).is_err());
    }
}
