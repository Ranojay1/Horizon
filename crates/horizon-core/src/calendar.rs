use chrono::{Datelike, Local, NaiveDate};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarSource {
    pub id: String,
    pub name: String,
    pub url: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarEvent {
    pub id: String,
    pub calendar_id: String,
    pub calendar_name: String,
    pub color: String,
    pub title: String,
    pub date: String,               // YYYY-MM-DD
    pub start_time: Option<String>, // HH:MM (None if all-day)
    pub end_time: Option<String>,
    pub all_day: bool,
    pub location: Option<String>,
}

pub fn unfold_ics(raw: &str) -> Vec<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for line in normalized.split('\n') {
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
            }
        } else {
            lines.push(line.to_string());
        }
    }
    lines
}

fn unescape_ics_text(s: &str) -> String {
    s.replace("\\n", " ")
        .replace("\\N", " ")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
        .trim()
        .to_string()
}

/// Parses an ICS date/datetime value like `20261205`, `20261205T143000Z`, or `20261205T143000`.
/// Returns `(YYYY-MM-DD, Option<HH:MM>, all_day)`.
pub fn parse_ics_datetime(val: &str) -> Option<(String, Option<String>, bool)> {
    let v = val.trim();
    if v.len() < 8 {
        return None;
    }
    let year = &v[0..4];
    let month = &v[4..6];
    let day = &v[6..8];
    if !year.chars().all(|c| c.is_ascii_digit())
        || !month.chars().all(|c| c.is_ascii_digit())
        || !day.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let date = format!("{}-{}-{}", year, month, day);

    if v.len() >= 15 && v.as_bytes()[8] == b'T' {
        let hh = &v[9..11];
        let mm = &v[11..13];
        if hh.chars().all(|c| c.is_ascii_digit()) && mm.chars().all(|c| c.is_ascii_digit()) {
            return Some((date, Some(format!("{}:{}", hh, mm)), false));
        }
    }

    Some((date, None, true))
}

pub fn parse_ics_events(raw: &str, source: &CalendarSource) -> Vec<CalendarEvent> {
    let lines = unfold_ics(raw);
    let mut events = Vec::new();

    let mut in_event = false;
    let mut uid = String::new();
    let mut summary = String::new();
    let mut dtstart = String::new();
    let mut dtend = String::new();
    let mut location = String::new();

    for line in lines {
        if line == "BEGIN:VEVENT" {
            in_event = true;
            uid.clear();
            summary.clear();
            dtstart.clear();
            dtend.clear();
            location.clear();
            continue;
        }
        if line == "END:VEVENT" {
            if in_event
                && let Some((date, start_time, all_day)) = parse_ics_datetime(&dtstart)
            {
                let end_time = parse_ics_datetime(&dtend).and_then(|(_, t, _)| t);
                let title = if summary.is_empty() {
                    "(Sin título)".to_string()
                } else {
                    unescape_ics_text(&summary)
                };
                let id = if uid.is_empty() {
                    format!("{}-{}-{}", source.id, date, events.len())
                } else {
                    format!("{}-{}", source.id, uid)
                };
                events.push(CalendarEvent {
                    id,
                    calendar_id: source.id.clone(),
                    calendar_name: source.name.clone(),
                    color: source.color.clone(),
                    title,
                    date,
                    start_time,
                    end_time,
                    all_day,
                    location: if location.is_empty() {
                        None
                    } else {
                        Some(unescape_ics_text(&location))
                    },
                });
            }
            in_event = false;
            continue;
        }

        if !in_event {
            continue;
        }

        if let Some((prop, val)) = line.split_once(':') {
            let prop_name = prop.split(';').next().unwrap_or(prop).to_ascii_uppercase();
            match prop_name.as_str() {
                "UID" => uid = val.trim().to_string(),
                "SUMMARY" => summary = val.to_string(),
                "DTSTART" => dtstart = val.trim().to_string(),
                "DTEND" => dtend = val.trim().to_string(),
                "LOCATION" => location = val.to_string(),
                _ => {}
            }
        }
    }

    events
}

/// Filters events from `today` onward up to `days_ahead`, preserving sorted order.
pub fn upcoming_events(
    events: &[CalendarEvent],
    today: NaiveDate,
    days_ahead: i64,
    limit: usize,
) -> Vec<CalendarEvent> {
    let cutoff = today + chrono::Duration::days(days_ahead.max(0));
    let today_s = format!("{:04}-{:02}-{:02}", today.year(), today.month(), today.day());
    let cutoff_s = format!(
        "{:04}-{:02}-{:02}",
        cutoff.year(),
        cutoff.month(),
        cutoff.day()
    );
    events
        .iter()
        .filter(|e| e.date >= today_s && e.date <= cutoff_s)
        .take(limit)
        .cloned()
        .collect()
}

pub fn upcoming_events_for_today(events: &[CalendarEvent], limit: usize) -> Vec<CalendarEvent> {
    let today = Local::now().date_naive();
    upcoming_events(events, today, 7, limit)
}

pub async fn fetch_calendar_events(
    sources: Vec<CalendarSource>,
) -> Result<Vec<CalendarEvent>, String> {
    let client = reqwest::Client::builder()
        .user_agent("Horizon-Native/0.1")
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;

    let mut all_events = Vec::new();
    let mut errors = Vec::new();

    for source in sources {
        let url = source.url.trim();
        if url.is_empty() {
            continue;
        }
        let normalized_url = if let Some(rest) = url.strip_prefix("webcal://") {
            format!("https://{}", rest)
        } else {
            url.to_string()
        };

        match client.get(&normalized_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(text) = resp.text().await {
                    all_events.extend(parse_ics_events(&text, &source));
                }
            }
            Ok(resp) => {
                let code = resp.status().as_u16();
                if code == 404 && normalized_url.contains("calendar.google.com") {
                    errors.push(format!(
                        "{} (HTTP 404: usa la dirección secreta iCal /basic.ics)",
                        source.name
                    ));
                } else {
                    errors.push(format!("{} (HTTP {})", source.name, code));
                }
            }
            Err(e) => errors.push(format!("{} ({})", source.name, e)),
        }
    }

    if all_events.is_empty() && !errors.is_empty() {
        return Err(format!("No se pudo sincronizar: {}", errors.join(", ")));
    }

    all_events.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| a.all_day.cmp(&b.all_day).reverse())
            .then_with(|| a.start_time.cmp(&b.start_time))
    });

    Ok(all_events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_folded_ics_and_unescapes() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:abc1\r\nSUMMARY:Reunión de\r\n  equipo\\, Q4\r\nDTSTART:20261229T153000Z\r\nDTEND:20261229T163000Z\r\nLOCATION:Sala\\; A\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:allday\r\nSUMMARY:Festivo\r\nDTSTART;VALUE=DATE:20261231\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let src = CalendarSource {
            id: "g1".to_string(),
            name: "Trabajo".to_string(),
            url: "https://example.com/a.ics".to_string(),
            color: "#60A5FA".to_string(),
        };
        let events = parse_ics_events(ics, &src);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].title, "Reunión de equipo, Q4");
        assert_eq!(events[0].date, "2026-12-29");
        assert_eq!(events[0].start_time.as_deref(), Some("15:30"));
        assert_eq!(events[0].end_time.as_deref(), Some("16:30"));
        assert_eq!(events[0].location.as_deref(), Some("Sala; A"));
        assert!(!events[0].all_day);

        assert_eq!(events[1].date, "2026-12-31");
        assert!(events[1].all_day);
        assert!(events[1].start_time.is_none());
    }

    #[test]
    fn filters_upcoming_events_window() {
        let src = CalendarSource {
            id: "c".into(),
            name: "C".into(),
            url: String::new(),
            color: "#fff".into(),
        };
        let evs = vec![
            CalendarEvent {
                id: "past".into(),
                calendar_id: src.id.clone(),
                calendar_name: src.name.clone(),
                color: src.color.clone(),
                title: "Pasado".into(),
                date: "2026-12-28".into(),
                start_time: None,
                end_time: None,
                all_day: true,
                location: None,
            },
            CalendarEvent {
                id: "today".into(),
                calendar_id: src.id.clone(),
                calendar_name: src.name.clone(),
                color: src.color.clone(),
                title: "Hoy".into(),
                date: "2026-12-29".into(),
                start_time: Some("18:00".into()),
                end_time: None,
                all_day: false,
                location: None,
            },
            CalendarEvent {
                id: "far".into(),
                calendar_id: src.id.clone(),
                calendar_name: src.name.clone(),
                color: src.color.clone(),
                title: "Lejano".into(),
                date: "2027-02-01".into(),
                start_time: None,
                end_time: None,
                all_day: true,
                location: None,
            },
        ];
        let today = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let filtered = upcoming_events(&evs, today, 7, 5);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "today");
    }
}
