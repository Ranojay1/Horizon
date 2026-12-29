use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(windows)]
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct SystemStats {
    pub cpu_percent: u8,
    pub ram_percent: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct HourlyForecast {
    pub time: String,
    pub temp_c: f32,
    pub weather_code: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct WeatherData {
    pub city: String,
    pub temp_c: f32,
    pub feels_like_c: f32,
    pub min_c: f32,
    pub max_c: f32,
    pub wind_kmh: f32,
    pub weather_code: u32,
    pub is_day: bool,
    pub hourly: Vec<HourlyForecast>,
}

#[cfg(windows)]
static PREV_CPU_TIMES: Mutex<Option<(u64, u64, u64)>> = Mutex::new(None);

#[cfg(windows)]
fn read_cpu_percent() -> u8 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();

    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_err() {
            return 0;
        }
    }

    let cur = (ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user));
    let mut guard = PREV_CPU_TIMES.lock().unwrap_or_else(|e| e.into_inner());

    let pct = if let Some(prev) = *guard {
        let d_idle = cur.0.saturating_sub(prev.0);
        let d_kernel = cur.1.saturating_sub(prev.1);
        let d_user = cur.2.saturating_sub(prev.2);
        let total = d_kernel.saturating_add(d_user);
        if total > 0 {
            let busy = total.saturating_sub(d_idle);
            ((busy as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8
        } else {
            0
        }
    } else {
        0
    };

    *guard = Some(cur);
    pct
}

#[cfg(windows)]
fn read_ram_stats() -> (u8, f32, f32) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        if GlobalMemoryStatusEx(&mut mem).is_err() {
            return (0, 0.0, 0.0);
        }
    }
    let total_gb = mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
    let avail_gb = mem.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
    let used_gb = (total_gb - avail_gb).max(0.0);
    (
        mem.dwMemoryLoad.min(100) as u8,
        (used_gb * 10.0).round() as f32 / 10.0,
        (total_gb * 10.0).round() as f32 / 10.0,
    )
}

pub fn get_system_stats() -> SystemStats {
    #[cfg(windows)]
    {
        let cpu_percent = read_cpu_percent();
        let (ram_percent, ram_used_gb, ram_total_gb) = read_ram_stats();
        SystemStats {
            cpu_percent,
            ram_percent,
            ram_used_gb,
            ram_total_gb,
        }
    }
    #[cfg(not(windows))]
    {
        SystemStats::default()
    }
}

pub fn weather_description_es(code: u32) -> &'static str {
    match code {
        0 => "Despejado",
        1 | 2 => "Poco nuboso",
        3 => "Nublado",
        45 | 48 => "Niebla",
        51 | 53 | 55 => "Llovizna",
        61 | 63 | 65 => "Lluvia",
        71 | 73 | 75 | 77 => "Nieve",
        80..=82 => "Chubascos",
        95 | 96 | 99 => "Tormenta",
        _ => "Variable",
    }
}

#[derive(Deserialize)]
struct IpWhoResp {
    city: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
}

pub async fn get_weather(city: Option<&str>) -> Result<WeatherData, String> {
    let client = crate::http_client()?;

    let (lat, lon, resolved_city) = if let Some(q) = city.filter(|s| !s.trim().is_empty()) {
        let resp = client
            .get("https://geocoding-api.open-meteo.com/v1/search")
            .query(&[
                ("name", q.trim()),
                ("count", "1"),
                ("language", "es"),
                ("format", "json"),
            ])
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let val: Value = resp.json().await.map_err(|e| e.to_string())?;
        let first = val
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .ok_or_else(|| format!("No se encontró la ciudad '{}'", q))?;
        let lat = first
            .get("latitude")
            .and_then(|v| v.as_f64())
            .ok_or("Sin latitud")?;
        let lon = first
            .get("longitude")
            .and_then(|v| v.as_f64())
            .ok_or("Sin longitud")?;
        let name = first
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(q.trim())
            .to_string();
        (lat, lon, name)
    } else {
        let resp = client
            .get("https://ipwho.is/")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let geo: IpWhoResp = resp.json().await.map_err(|e| e.to_string())?;
        let lat = geo.latitude.ok_or("No se pudo detectar ubicación")?;
        let lon = geo.longitude.ok_or("No se pudo detectar ubicación")?;
        let name = geo.city.unwrap_or_else(|| "Tu ubicación".to_string());
        (lat, lon, name)
    };

    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,is_day&hourly=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=2",
        lat, lon
    );

    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;

    let cur = val.get("current").ok_or("Sin datos actuales de clima")?;
    let temp_c = cur.get("temperature_2m").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let feels_like_c = cur
        .get("apparent_temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c as f64) as f32;
    let weather_code = cur.get("weather_code").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let wind_kmh = cur.get("wind_speed_10m").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
    let is_day = cur.get("is_day").and_then(|v| v.as_u64()).unwrap_or(1) == 1;
    let cur_time = cur.get("time").and_then(|v| v.as_str()).unwrap_or("");

    let min_c = val
        .get("daily")
        .and_then(|d| d.get("temperature_2m_min"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c as f64) as f32;
    let max_c = val
        .get("daily")
        .and_then(|d| d.get("temperature_2m_max"))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c as f64) as f32;

    let mut hourly = Vec::new();
    if let (Some(times), Some(temps), Some(codes)) = (
        val.get("hourly")
            .and_then(|h| h.get("time"))
            .and_then(|v| v.as_array()),
        val.get("hourly")
            .and_then(|h| h.get("temperature_2m"))
            .and_then(|v| v.as_array()),
        val.get("hourly")
            .and_then(|h| h.get("weather_code"))
            .and_then(|v| v.as_array()),
    ) {
        let cur_hour_prefix = cur_time.get(0..13).unwrap_or("");
        for (i, time_val) in times.iter().enumerate() {
            let t_str = time_val.as_str().unwrap_or("");
            if !cur_hour_prefix.is_empty() && t_str.get(0..13).unwrap_or("") <= cur_hour_prefix {
                continue;
            }
            let hhmm = t_str.get(11..16).unwrap_or(t_str).to_string();
            let tc = temps.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let wc = codes.get(i).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            hourly.push(HourlyForecast {
                time: hhmm,
                temp_c: tc,
                weather_code: wc,
            });
            if hourly.len() >= 5 {
                break;
            }
        }
    }

    Ok(WeatherData {
        city: resolved_city,
        temp_c,
        feels_like_c,
        min_c,
        max_c,
        wind_kmh,
        weather_code,
        is_day,
        hourly,
    })
}
