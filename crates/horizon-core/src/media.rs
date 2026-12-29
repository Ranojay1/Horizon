use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::sync::Mutex;

#[cfg(windows)]
type ThumbCacheEntry = (String, Option<(String, [f32; 3])>);
#[cfg(windows)]
static THUMB_CACHE: Mutex<Option<ThumbCacheEntry>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct MediaState {
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    /// Cache key inside `crate::icons` pointing to the decoded premultiplied `BgraBitmap` album art.
    pub art_key: Option<String>,
    /// Dominant accent RGB extracted from the album art for subtle optical glass tinting.
    pub accent_rgb: Option<[f32; 3]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsResult {
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LyricLine {
    pub time_secs: f64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedLyrics {
    pub lines: Vec<LyricLine>,
    pub plain: Vec<String>,
}

impl ParsedLyrics {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.plain.is_empty()
    }

    pub fn from_result(res: &LyricsResult) -> Self {
        let lines = res
            .synced_lyrics
            .as_deref()
            .map(parse_lrc)
            .unwrap_or_default();
        let plain = res
            .plain_lyrics
            .as_deref()
            .map(|p| {
                p.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();
        Self { lines, plain }
    }
}

/// Parses standard LRC timestamps (`[mm:ss.xx]`, `[mm:ss.xxx]`, or `[mm:ss]`) into sorted lines.
pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some((mm_s, ss_s)) = tag.split_once(':')
                && let Ok(mm) = mm_s.parse::<u32>()
                && let Ok(ss) = ss_s.parse::<f64>()
                && ss.is_finite()
                && ss >= 0.0
            {
                timestamps.push(mm as f64 * 60.0 + ss);
            }
            rest = &rest[close + 1..];
        }
        let text = rest.trim();
        if !timestamps.is_empty() && !text.is_empty() {
            for t in timestamps {
                out.push(LyricLine {
                    time_secs: t,
                    text: text.to_string(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.time_secs.total_cmp(&b.time_secs));
    out
}

/// Returns the index of the currently active synced lyric line for `pos_secs`.
pub fn active_lyric_index(lines: &[LyricLine], pos_secs: f64) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let mut active = None;
    for (i, line) in lines.iter().enumerate() {
        if line.time_secs <= pos_secs + 0.15 {
            active = Some(i);
        } else {
            break;
        }
    }
    active
}

#[cfg(windows)]
fn read_smtc_state() -> MediaState {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::DataReader;

    let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return MediaState::default();
    };
    let Ok(manager) = op.get() else {
        return MediaState::default();
    };
    let Ok(session) = manager.GetCurrentSession() else {
        return MediaState::default();
    };

    let Ok(props_op) = session.TryGetMediaPropertiesAsync() else {
        return MediaState::default();
    };
    let Ok(props) = props_op.get() else {
        return MediaState::default();
    };

    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();

    let is_playing = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map(|status| status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (position_secs, duration_secs) = session
        .GetTimelineProperties()
        .map(|tl| {
            let raw_pos = tl
                .Position()
                .map(|d| d.Duration as f64 / 10_000_000.0)
                .unwrap_or(0.0);
            let end = tl
                .EndTime()
                .map(|d| d.Duration as f64 / 10_000_000.0)
                .unwrap_or(0.0);
            let updated = tl.LastUpdatedTime().map(|dt| dt.UniversalTime).unwrap_or(0);

            let pos = if is_playing && updated > 0 {
                let now_unix_100ns = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| (d.as_nanos() / 100) as i64)
                    .unwrap_or(0);
                let now_filetime = now_unix_100ns + 116_444_736_000_000_000;
                if now_filetime > updated {
                    let delta = (now_filetime - updated) as f64 / 10_000_000.0;
                    if delta < 3600.0 {
                        let est = raw_pos + delta;
                        if end > 0.0 { est.min(end) } else { est }
                    } else {
                        raw_pos
                    }
                } else {
                    raw_pos
                }
            } else {
                raw_pos
            };

            (pos.max(0.0), end.max(0.0))
        })
        .unwrap_or((0.0, 0.0));

    let has_session = !title.is_empty() || !artist.is_empty();
    let (art_key, accent_rgb) = if has_session {
        let cache_key = format!("media_art::{}::{}", artist, title);
        let cached = THUMB_CACHE
            .lock()
            .ok()
            .and_then(|g| g.as_ref().filter(|(k, _)| k == &cache_key).map(|(_, v)| v.clone()));
        match cached {
            Some(Some((k, rgb))) => (Some(k), Some(rgb)),
            Some(None) => (None, None),
            None => {
                let loaded = (|| -> Option<(String, [f32; 3])> {
                    let thumb_ref = props.Thumbnail().ok()?;
                    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
                    let size = stream.Size().ok()? as u32;
                    if size == 0 || size > 5_000_000 {
                        return None;
                    }
                    let input = stream.GetInputStreamAt(0).ok()?;
                    let reader = DataReader::CreateDataReader(&input).ok()?;
                    let bytes_loaded = reader.LoadAsync(size).ok()?.get().ok()?;
                    let mut buf = vec![0u8; bytes_loaded as usize];
                    reader.ReadBytes(&mut buf).ok()?;
                    let bmp = crate::wic::decode_image_to_bgra(&buf, 160)?;
                    let rgb = crate::wic::dominant_color_rgb(&bmp);
                    // Evict previous track art so only the current album cover sits in RAM/VRAM
                    if let Ok(g) = THUMB_CACHE.lock()
                        && let Some((_, Some((ref prev_key, _)))) = *g
                    {
                        crate::icons::remove_cached_icon(prev_key);
                    }
                    crate::icons::put_cached_icon(&cache_key, bmp);
                    Some((cache_key.clone(), rgb))
                })();
                if let Ok(mut g) = THUMB_CACHE.lock() {
                    *g = Some((cache_key, loaded.clone()));
                }
                match loaded {
                    Some((k, rgb)) => (Some(k), Some(rgb)),
                    None => (None, None),
                }
            }
        }
    } else {
        (None, None)
    };

    MediaState {
        has_session,
        title,
        artist,
        album,
        is_playing,
        position_secs,
        duration_secs,
        art_key,
        accent_rgb,
    }
}

#[cfg(not(windows))]
fn read_smtc_state() -> MediaState {
    MediaState::default()
}

#[cfg(windows)]
fn send_smtc_control(action: &str) -> Result<(), String> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;

    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let session = manager.GetCurrentSession().map_err(|e| e.to_string())?;

    match action {
        "play_pause" => {
            let _ = session
                .TryTogglePlayPauseAsync()
                .map_err(|e| e.to_string())?
                .get();
        }
        "next" => {
            let _ = session
                .TrySkipNextAsync()
                .map_err(|e| e.to_string())?
                .get();
        }
        "previous" => {
            let _ = session
                .TrySkipPreviousAsync()
                .map_err(|e| e.to_string())?
                .get();
        }
        _ => return Err(format!("Acción desconocida: {}", action)),
    }
    Ok(())
}

#[cfg(not(windows))]
fn send_smtc_control(_action: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
fn seek_smtc_position(position_secs: f64) -> Result<(), String> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;

    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let session = manager.GetCurrentSession().map_err(|e| e.to_string())?;

    let clamped_secs = position_secs.max(0.0);
    let requested_100ns = (clamped_secs * 10_000_000.0).round() as i64;
    let target_100ns = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let start = tl.StartTime().map(|d| d.Duration).unwrap_or(0);
            let end = tl.EndTime().map(|d| d.Duration).unwrap_or(0);
            let abs = start.saturating_add(requested_100ns);
            if end > start {
                abs.clamp(start, end)
            } else {
                abs.max(0)
            }
        })
        .unwrap_or_else(|| requested_100ns.max(0));

    let _ = session
        .TryChangePlaybackPositionAsync(target_100ns)
        .map_err(|e| e.to_string())?
        .get();
    Ok(())
}

#[cfg(not(windows))]
fn seek_smtc_position(_position_secs: f64) -> Result<(), String> {
    Ok(())
}

pub fn get_media_state() -> MediaState {
    read_smtc_state()
}

pub fn media_control(action: &str) -> Result<(), String> {
    send_smtc_control(action)
}

pub fn media_seek(position_secs: f64) -> Result<(), String> {
    seek_smtc_position(position_secs)
}

#[derive(Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

pub fn clean_track_title(raw: &str) -> String {
    let mut s = raw.to_string();
    for pat in [
        "(Official",
        "(official",
        "[Official",
        "[official",
        "(Lyrics",
        "[Lyrics",
        "(Audio",
        "[Audio",
        "(Music Video",
        "(Visualizer",
        "(feat.",
        "(ft.",
        "(Remastered",
        " - Topic",
    ] {
        if let Some(idx) = s.find(pat) {
            s.truncate(idx);
        }
    }
    s.trim().to_string()
}

pub async fn fetch_lyrics(artist: &str, title: &str) -> Result<LyricsResult, String> {
    let clean_title = clean_track_title(title);
    let clean_artist = artist.replace(" - Topic", "").trim().to_string();

    let client = crate::http_client()?;

    if !clean_artist.is_empty()
        && !clean_title.is_empty()
        && let Ok(r) = client
            .get("https://lrclib.net/api/get")
            .query(&[
                ("artist_name", clean_artist.as_str()),
                ("track_name", clean_title.as_str()),
            ])
            .send()
            .await
        && r.status().is_success()
        && let Ok(data) = r.json::<LrcLibResponse>().await
        && (data.synced_lyrics.is_some() || data.plain_lyrics.is_some())
    {
        return Ok(LyricsResult {
            synced_lyrics: data.synced_lyrics,
            plain_lyrics: data.plain_lyrics,
        });
    }

    let query = format!("{} {}", clean_artist, clean_title).trim().to_string();
    if query.is_empty() {
        return Ok(LyricsResult {
            synced_lyrics: None,
            plain_lyrics: None,
        });
    }

    let resp = client
        .get("https://lrclib.net/api/search")
        .query(&[("q", query.as_str())])
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Ok(LyricsResult {
            synced_lyrics: None,
            plain_lyrics: None,
        });
    }

    let list: Vec<LrcLibResponse> = resp.json().await.unwrap_or_default();
    let best = list
        .iter()
        .find(|item| item.synced_lyrics.is_some())
        .or_else(|| list.first());

    Ok(match best {
        Some(item) => LyricsResult {
            synced_lyrics: item.synced_lyrics.clone(),
            plain_lyrics: item.plain_lyrics.clone(),
        },
        None => LyricsResult {
            synced_lyrics: None,
            plain_lyrics: None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_youtube_and_official_suffixes() {
        assert_eq!(
            clean_track_title("Midnight City (Official Video)"),
            "Midnight City"
        );
        assert_eq!(clean_track_title("Track [Lyrics]"), "Track");
    }

    #[test]
    fn parses_lrc_and_finds_active_line() {
        let raw = "[00:05.00] First line\n[00:10.50][00:20.00] Repeated chorus\n[ar: Artist]\n";
        let lines = parse_lrc(raw);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[1].text, "Repeated chorus");
        assert_eq!(lines[2].time_secs, 20.0);
        assert_eq!(active_lyric_index(&lines, 1.0), None);
        assert_eq!(active_lyric_index(&lines, 5.1), Some(0));
        assert_eq!(active_lyric_index(&lines, 12.0), Some(1));
        assert_eq!(active_lyric_index(&lines, 25.0), Some(2));
    }
}
