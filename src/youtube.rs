//! Welche Adressen ins YouTube-Fenster gehören.

use url::Url;

/// Gehört diese Adresse zu YouTube?
pub fn is_youtube(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("");
    url.scheme() == "https"
        && (host == "youtu.be" || host == "youtube.com" || host.ends_with(".youtube.com"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_youtube_opens_in_the_video_window() {
        let yes = |s: &str| is_youtube(&Url::parse(s).unwrap());
        assert!(yes("https://www.youtube.com/watch?v=x"));
        assert!(yes("https://youtu.be/x"));
        assert!(!yes("https://youtube.com.evil.test/"));
        assert!(!yes("https://notyoutube.com/"));
        assert!(!yes("http://www.youtube.com/"));
    }
}
