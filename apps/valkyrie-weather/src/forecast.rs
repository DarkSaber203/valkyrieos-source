//! The forecast: where it is for, fetching it from Open-Meteo (free, no account or key), reading
//! it, and keeping the last one for when there is no connection.

use std::{fs, io, path::{Path, PathBuf}, process::Command};

use serde::{Deserialize, Serialize};
use valkyrie_core::dirs;

/// A place picked from a search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    /// "Oslo, Norway" or "Springfield, Illinois, United States".
    pub region: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// What the app remembers between runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub place: Option<Place>,
    pub fahrenheit: bool,
    pub animations: bool,
    pub saved_places: Vec<Place>,
    #[serde(default)]
    pub saved_places_initialized: bool,
    /// Zero means manual refresh only; otherwise the selected interval in minutes.
    pub refresh_minutes: u16,
    /// 24, 48 or 72 hourly points in the timeline and chart.
    pub hours_to_show: u16,
    /// Forecast-based notifications are opt-in and run only while Skaði is open.
    pub alerts_enabled: bool,
    pub alerts_seen: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            place: None,
            fahrenheit: uses_fahrenheit(),
            animations: true,
            saved_places: Vec::new(),
            saved_places_initialized: false,
            refresh_minutes: 30,
            hours_to_show: 24,
            alerts_enabled: false,
            alerts_seen: Vec::new(),
        }
    }
}

/// The United States and a few others measure in °F; everyone else in °C.
fn uses_fahrenheit() -> bool {
    let locale = ["LC_MEASUREMENT", "LC_ALL", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    ["US", "LR", "MM", "BS", "KY", "PW", "FM", "MH"]
        .iter()
        .any(|region| locale.contains(&format!("_{region}")) || locale.contains(&format!("-{region}")) || locale == *region)
}

fn prefs_path() -> PathBuf {
    dirs::config().join("valkyrie").join("weather.json")
}

fn cache_path() -> PathBuf {
    dirs::cache().join("valkyrie-weather.json")
}

pub fn load_prefs() -> Prefs {
    let mut prefs: Prefs = fs::read_to_string(prefs_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if !prefs.saved_places_initialized {
        if let Some(place) = prefs.place.clone() {
            if !prefs.saved_places.iter().any(|saved| same_place(saved, &place)) {
                prefs.saved_places.insert(0, place);
            }
        }
        prefs.saved_places_initialized = true;
        save_prefs(&prefs);
    }
    prefs
}

pub fn same_place(left: &Place, right: &Place) -> bool {
    (left.latitude - right.latitude).abs() < 0.0001 && (left.longitude - right.longitude).abs() < 0.0001
}

pub fn save_prefs(prefs: &Prefs) {
    let path = prefs_path();
    if let Some(folder) = path.parent() {
        let _ = fs::create_dir_all(folder);
    }
    if let Ok(text) = serde_json::to_string_pretty(prefs) {
        let _ = atomic_write(&path, text.as_bytes());
    }
}

/// The last forecast fetched, with the place and units it was for and when it came.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saved {
    pub place: Place,
    pub fahrenheit: bool,
    /// Seconds since 1970.
    pub fetched: u64,
    pub body: String,
    #[serde(default)]
    pub air_quality_body: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CacheFile {
    Many(Vec<Saved>),
    One(Saved),
}

fn load_cache() -> Vec<Saved> {
    let Ok(text) = fs::read_to_string(cache_path()) else { return Vec::new() };
    match serde_json::from_str(&text) {
        Ok(CacheFile::Many(items)) => items,
        Ok(CacheFile::One(item)) => vec![item],
        Err(_) => Vec::new(),
    }
}

pub fn load_saved(place: &Place, fahrenheit: bool) -> Option<Saved> {
    load_cache().into_iter().find(|saved| same_place(&saved.place, place) && saved.fahrenheit == fahrenheit)
}

pub fn save_saved(saved: &Saved) {
    let path = cache_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut cache = load_cache();
    cache.retain(|item| !same_place(&item.place, &saved.place) || item.fahrenheit != saved.fahrenheit);
    cache.insert(0, saved.clone());
    cache.truncate(12);
    if let Ok(text) = serde_json::to_string(&cache) {
        let _ = atomic_write(&path, text.as_bytes());
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    let result = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

pub fn now_seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn get(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args([
            "--silent", "--show-error", "--fail", "--location", "--globoff",
            "--proto", "=https", "--proto-redir", "=https", "--max-time", "12",
            "--max-filesize", "2097152", "--", url,
        ])
        .output()
        .map_err(|_| "Could not start curl to contact the weather service".to_string())?;
    if output.status.success() {
        return String::from_utf8(output.stdout).map_err(|_| "The weather service returned invalid text".into());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    if stderr.contains("timed out") {
        Err("The weather service took too long to respond".into())
    } else if stderr.contains("http response code said error") || stderr.contains("returned error") {
        Err("The weather service returned an HTTP error".into())
    } else if stderr.contains("could not resolve") || stderr.contains("failed to connect") || stderr.contains("network is unreachable") {
        Err("Could not connect to the weather service".into())
    } else {
        Err("The weather request failed; check the connection and try again".into())
    }
}

/// Encodes a search for a URL.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn search_url(query: &str) -> String {
    format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=en&format=json", escape(query.trim()))
}

pub fn forecast_url(place: &Place, fahrenheit: bool) -> String {
    let units = if fahrenheit {
        "&temperature_unit=fahrenheit&wind_speed_unit=mph&precipitation_unit=inch"
    } else {
        ""
    };
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
         &current=temperature_2m,apparent_temperature,dew_point_2m,relative_humidity_2m,is_day,weather_code,wind_speed_10m,wind_direction_10m,wind_gusts_10m,pressure_msl,visibility,precipitation,uv_index\
         &hourly=temperature_2m,weather_code,precipitation_probability,precipitation,wind_speed_10m,wind_direction_10m,wind_gusts_10m,pressure_msl,visibility,uv_index\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,precipitation_sum,wind_speed_10m_max,wind_direction_10m_dominant,uv_index_max,sunrise,sunset\
         &timezone=auto&forecast_days=7{units}",
        place.latitude, place.longitude
    )
}

/// Looks up places by name (blocking: run it off the UI thread).
pub fn search(query: &str) -> Result<Vec<Place>, String> {
    parse_search(&get(&search_url(query))?)
}

/// Request approximate, city-level location from GeoClue. Location is read only after the user
/// clicks the control; the returned coordinates are then used by the normal Open-Meteo request.
pub async fn current_location() -> Result<Place, String> {
    let connection = zbus::Connection::system().await.map_err(|_| "Location service is unavailable; install or enable GeoClue to use this option".to_string())?;
    let manager = zbus::Proxy::new(
        &connection,
        "org.freedesktop.GeoClue2",
        "/org/freedesktop/GeoClue2/Manager",
        "org.freedesktop.GeoClue2.Manager",
    )
    .await
    .map_err(|_| "GeoClue is not available on this system".to_string())?;
    let client_path: zbus::zvariant::OwnedObjectPath = manager.call("GetClient", &()).await.map_err(|_| "GeoClue could not create a location session".to_string())?;
    let client = zbus::Proxy::new(&connection, "org.freedesktop.GeoClue2", client_path.as_str(), "org.freedesktop.GeoClue2.Client")
        .await
        .map_err(|_| "GeoClue could not create a location session".to_string())?;
    client.set_property("DesktopId", "org.valkyrieos.Weather").await.map_err(|_| "GeoClue did not authorize Skaði".to_string())?;
    // GeoClue accuracy 4 requests city-level location and avoids asking for street-level precision.
    client.set_property("RequestedAccuracyLevel", 4u32).await.map_err(|_| "GeoClue could not set location accuracy".to_string())?;
    client.set_property("TimeThreshold", 0u32).await.map_err(|_| "GeoClue could not start the location lookup".to_string())?;
    client.call_method("Start", &()).await.map_err(|_| "Location access was denied or GeoClue has no location source".to_string())?;
    let result = async {
        for _ in 0..50 {
            let location_path: zbus::zvariant::OwnedObjectPath = client.get_property("Location").await.map_err(|_| "GeoClue could not read the location".to_string())?;
            if location_path.as_str() != "/" {
                let location = zbus::Proxy::new(&connection, "org.freedesktop.GeoClue2", location_path.as_str(), "org.freedesktop.GeoClue2.Location")
                    .await
                    .map_err(|_| "GeoClue returned an invalid location".to_string())?;
                let latitude: f64 = location.get_property("Latitude").await.map_err(|_| "GeoClue returned an invalid latitude".to_string())?;
                let longitude: f64 = location.get_property("Longitude").await.map_err(|_| "GeoClue returned an invalid longitude".to_string())?;
                let description: String = location.get_property("Description").await.unwrap_or_default();
                if !latitude.is_finite() || !longitude.is_finite() || !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
                    return Err("GeoClue returned coordinates outside the valid range".into());
                }
                let region = if description.is_empty() { format!("{latitude:.2}, {longitude:.2}") } else { description };
                return Ok(Place { name: "Current location".into(), region, latitude, longitude });
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        Err("GeoClue did not provide a location in time".into())
    }.await;
    let _ = client.call_method("Stop", &()).await;
    result
}

/// Fetches the forecast (blocking).
pub fn fetch(place: &Place, fahrenheit: bool) -> Result<Saved, String> {
    // Fetch the optional air-quality forecast alongside the primary forecast. If that service is
    // unavailable, keep weather working; both requests share the same timeout budget.
    let (weather_result, air_result) = std::thread::scope(|scope| {
        let air = scope.spawn(|| get(&air_quality_url(place)));
        let weather = get(&forecast_url(place, fahrenheit));
        (weather, air.join().unwrap_or_else(|_| Err("Air-quality lookup failed".into())))
    });
    let body = weather_result?;
    parse(&body)?;
    let air_quality_body = air_result.ok();
    Ok(Saved { place: place.clone(), fahrenheit, fetched: now_seconds(), body, air_quality_body })
}

pub fn air_quality_url(place: &Place) -> String {
    format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.4}&longitude={:.4}&hourly=us_aqi,european_aqi,pm2_5,pm10,ozone,grass_pollen,birch_pollen,ragweed_pollen&timezone=auto&forecast_hours=24",
        place.latitude, place.longitude
    )
}

/// Local forecast notices for the next six hours. These are calculated from forecast data, not
/// official government warning feeds; callers should label them as forecast heads-ups.
pub fn alerts(saved: &Saved) -> Vec<(String, String)> {
    let Ok(forecast) = parse(&saved.body) else { return Vec::new() };
    // One notice of each kind per place and day: hour labels carry no date, and keying on the hour
    // would send a new notice at every refresh while (say) a frost lasts.
    let day = forecast.now.time.get(..10).unwrap_or(&forecast.now.time);
    let place_key = format!("{:.2}:{:.2}:{day}", saved.place.latitude, saved.place.longitude);
    let mut notices = Vec::new();
    for hour in forecast.hours.iter().take(6) {
        let time_key = place_key.as_str();
        if hour.code >= 95 {
            notices.push((format!("storm:{time_key}"), format!("Thunderstorms are in the forecast around {}.", hour.time)));
        }
        if hour.rain_chance.is_some_and(|chance| chance >= 70.0) {
            notices.push((format!("rain:{time_key}"), format!("A high chance of precipitation is forecast around {}.", hour.time)));
        }
        if hour.temperature <= if saved.fahrenheit { 32.0 } else { 0.0 } {
            notices.push((format!("frost:{time_key}"), format!("Freezing temperatures are forecast around {}.", hour.time)));
        }
        if hour.wind_gust.is_some_and(|gust| gust >= if saved.fahrenheit { 31.0 } else { 50.0 }) {
            notices.push((format!("wind:{time_key}"), format!("Strong wind gusts are forecast around {}.", hour.time)));
        }
    }
    notices.sort_by(|a, b| a.0.cmp(&b.0));
    notices.dedup_by(|a, b| a.0 == b.0);
    notices.truncate(3);
    notices
}

pub fn parse_search(body: &str) -> Result<Vec<Place>, String> {
    #[derive(Deserialize)]
    struct Found {
        #[serde(default)]
        results: Vec<Hit>,
    }
    #[derive(Deserialize)]
    struct Hit {
        name: String,
        latitude: f64,
        longitude: f64,
        country: Option<String>,
        admin1: Option<String>,
    }
    let found: Found = serde_json::from_str(body).map_err(|e| e.to_string())?;
    Ok(found
        .results
        .into_iter()
        .map(|h| {
            let mut parts = vec![h.name.clone()];
            parts.extend(h.admin1.filter(|a| *a != h.name));
            parts.extend(h.country);
            Place { region: parts.join(", "), name: h.name, latitude: h.latitude, longitude: h.longitude }
        })
        .collect())
}

/// The weather now.
#[derive(Debug, Clone, PartialEq)]
pub struct Now {
    pub temperature: f64,
    pub feels_like: f64,
    pub dew_point: Option<f64>,
    pub humidity: f64,
    pub wind: f64,
    pub wind_direction: Option<f64>,
    pub wind_gust: Option<f64>,
    pub pressure: Option<f64>,
    pub visibility: Option<f64>,
    pub precipitation: Option<f64>,
    pub uv_index: Option<f64>,
    pub code: u8,
    pub day: bool,
    /// Local time at the place, `2026-12-13T03:45`.
    pub time: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hour {
    /// `03:00`.
    pub time: String,
    pub temperature: f64,
    pub code: u8,
    pub rain_chance: Option<f64>,
    pub precipitation: Option<f64>,
    pub wind: Option<f64>,
    pub wind_gust: Option<f64>,
    pub wind_direction: Option<f64>,
    pub pressure: Option<f64>,
    pub uv_index: Option<f64>,
    pub visibility: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    /// `2026-12-13`.
    pub date: String,
    pub code: u8,
    pub high: f64,
    pub low: f64,
    pub rain_chance: Option<f64>,
    pub precipitation: Option<f64>,
    pub wind_max: Option<f64>,
    pub wind_direction: Option<f64>,
    pub uv_max: Option<f64>,
    pub sunrise: String,
    pub sunset: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Forecast {
    pub now: Now,
    /// The next 24 hours from now.
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
    pub temperature_unit: String,
    pub wind_unit: String,
    pub precipitation_unit: String,
    pub pressure_unit: String,
    pub distance_unit: String,
    pub air_quality: Option<AirQuality>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AirQuality {
    pub time: String,
    pub us_aqi: Option<f64>,
    pub european_aqi: Option<f64>,
    pub pm25: Option<f64>,
    pub pm10: Option<f64>,
    pub ozone: Option<f64>,
    pub grass_pollen: Option<f64>,
    pub birch_pollen: Option<f64>,
    pub ragweed_pollen: Option<f64>,
}

pub fn parse(body: &str) -> Result<Forecast, String> {
    parse_with_hours(body, 24)
}

pub fn parse_with_hours(body: &str, hours_to_show: u16) -> Result<Forecast, String> {
    #[derive(Deserialize)]
    struct Raw {
        current: RawNow,
        current_units: RawUnits,
        hourly: RawHours,
        daily: RawDays,
    }
    #[derive(Deserialize)]
    struct RawUnits {
        temperature_2m: String,
        wind_speed_10m: String,
        #[serde(default)]
        precipitation: String,
        #[serde(default)]
        pressure_msl: String,
        #[serde(default)]
        visibility: String,
    }
    #[derive(Deserialize)]
    struct RawNow {
        time: String,
        temperature_2m: f64,
        apparent_temperature: f64,
        #[serde(default)]
        dew_point_2m: Option<f64>,
        relative_humidity_2m: f64,
        is_day: u8,
        weather_code: u8,
        wind_speed_10m: f64,
        #[serde(default)]
        wind_direction_10m: Option<f64>,
        #[serde(default)]
        wind_gusts_10m: Option<f64>,
        #[serde(default)]
        pressure_msl: Option<f64>,
        #[serde(default)]
        visibility: Option<f64>,
        #[serde(default)]
        precipitation: Option<f64>,
        #[serde(default)]
        uv_index: Option<f64>,
    }
    #[derive(Deserialize)]
    struct RawHours {
        time: Vec<String>,
        temperature_2m: Vec<Option<f64>>,
        weather_code: Vec<Option<u8>>,
        precipitation_probability: Vec<Option<f64>>,
        #[serde(default)]
        precipitation: Vec<Option<f64>>,
        #[serde(default)]
        wind_speed_10m: Vec<Option<f64>>,
        #[serde(default)]
        wind_direction_10m: Vec<Option<f64>>,
        #[serde(default)]
        wind_gusts_10m: Vec<Option<f64>>,
        #[serde(default)]
        pressure_msl: Vec<Option<f64>>,
        #[serde(default)]
        uv_index: Vec<Option<f64>>,
        #[serde(default)]
        visibility: Vec<Option<f64>>,
    }
    #[derive(Deserialize)]
    struct RawDays {
        time: Vec<String>,
        weather_code: Vec<Option<u8>>,
        temperature_2m_max: Vec<Option<f64>>,
        temperature_2m_min: Vec<Option<f64>>,
        precipitation_probability_max: Vec<Option<f64>>,
        #[serde(default)]
        precipitation_sum: Vec<Option<f64>>,
        #[serde(default)]
        wind_speed_10m_max: Vec<Option<f64>>,
        #[serde(default)]
        wind_direction_10m_dominant: Vec<Option<f64>>,
        #[serde(default)]
        uv_index_max: Vec<Option<f64>>,
        sunrise: Vec<String>,
        sunset: Vec<String>,
    }
    let raw: Raw = serde_json::from_str(body).map_err(|e| format!("The weather service sent something unexpected: {e}"))?;
    let c = raw.current;
    // Hours from the current one on (the service gives whole days from midnight).
    let this_hour = c.time.get(..13).unwrap_or(&c.time).to_string();
    let start = raw.hourly.time.iter().position(|t| t.get(..13) >= Some(this_hour.as_str())).unwrap_or(0);
    let h = &raw.hourly;
    let hours = (start..h.time.len())
        .take(usize::from(hours_to_show.clamp(24, 72)))
        .filter_map(|i| {
            Some(Hour {
                time: h.time[i].get(11..16)?.to_string(),
                temperature: (*h.temperature_2m.get(i)?)?,
                code: (*h.weather_code.get(i)?)?,
                rain_chance: h.precipitation_probability.get(i).copied().flatten(),
                precipitation: h.precipitation.get(i).copied().flatten(),
                wind: h.wind_speed_10m.get(i).copied().flatten(),
                wind_gust: h.wind_gusts_10m.get(i).copied().flatten(),
                wind_direction: h.wind_direction_10m.get(i).copied().flatten(),
                pressure: h.pressure_msl.get(i).copied().flatten(),
                uv_index: h.uv_index.get(i).copied().flatten(),
                visibility: h.visibility.get(i).copied().flatten(),
            })
        })
        .collect();
    let d = &raw.daily;
    let days = (0..d.time.len())
        .filter_map(|i| {
            Some(Day {
                date: d.time[i].clone(),
                code: (*d.weather_code.get(i)?)?,
                high: (*d.temperature_2m_max.get(i)?)?,
                low: (*d.temperature_2m_min.get(i)?)?,
                rain_chance: d.precipitation_probability_max.get(i).copied().flatten(),
                precipitation: d.precipitation_sum.get(i).copied().flatten(),
                wind_max: d.wind_speed_10m_max.get(i).copied().flatten(),
                wind_direction: d.wind_direction_10m_dominant.get(i).copied().flatten(),
                uv_max: d.uv_index_max.get(i).copied().flatten(),
                sunrise: d.sunrise.get(i).and_then(|t| t.get(11..16)).unwrap_or("").to_string(),
                sunset: d.sunset.get(i).and_then(|t| t.get(11..16)).unwrap_or("").to_string(),
            })
        })
        .collect();
    Ok(Forecast {
        now: Now {
            temperature: c.temperature_2m,
            feels_like: c.apparent_temperature,
            dew_point: c.dew_point_2m,
            humidity: c.relative_humidity_2m,
            wind: c.wind_speed_10m,
            wind_direction: c.wind_direction_10m,
            wind_gust: c.wind_gusts_10m,
            pressure: c.pressure_msl,
            visibility: c.visibility,
            precipitation: c.precipitation,
            uv_index: c.uv_index,
            code: c.weather_code,
            day: c.is_day == 1,
            time: c.time,
        },
        hours,
        days,
        temperature_unit: raw.current_units.temperature_2m,
        wind_unit: raw.current_units.wind_speed_10m,
        precipitation_unit: raw.current_units.precipitation,
        pressure_unit: raw.current_units.pressure_msl,
        distance_unit: raw.current_units.visibility,
        air_quality: None,
    })
}

pub fn parse_saved(saved: &Saved, hours_to_show: u16) -> Result<Forecast, String> {
    let mut forecast = parse_with_hours(&saved.body, hours_to_show)?;
    if let Some(body) = &saved.air_quality_body {
        forecast.air_quality = parse_air_quality(body, &forecast.now.time).ok();
    }
    Ok(forecast)
}

fn parse_air_quality(body: &str, local_time: &str) -> Result<AirQuality, String> {
    #[derive(Deserialize)]
    struct Raw { hourly: Hourly }
    #[derive(Deserialize)]
    struct Hourly {
        time: Vec<String>,
        #[serde(default)] us_aqi: Vec<Option<f64>>,
        #[serde(default)] european_aqi: Vec<Option<f64>>,
        #[serde(default)] pm2_5: Vec<Option<f64>>,
        #[serde(default)] pm10: Vec<Option<f64>>,
        #[serde(default)] ozone: Vec<Option<f64>>,
        #[serde(default)] grass_pollen: Vec<Option<f64>>,
        #[serde(default)] birch_pollen: Vec<Option<f64>>,
        #[serde(default)] ragweed_pollen: Vec<Option<f64>>,
    }
    let raw: Raw = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let hour = local_time.get(..13).unwrap_or(local_time);
    let index = raw.hourly.time.iter().position(|time| time.get(..13) >= Some(hour)).unwrap_or(0);
    let value = |values: &[Option<f64>]| values.get(index).copied().flatten();
    Ok(AirQuality {
        time: raw.hourly.time.get(index).cloned().unwrap_or_default(),
        us_aqi: value(&raw.hourly.us_aqi),
        european_aqi: value(&raw.hourly.european_aqi),
        pm25: value(&raw.hourly.pm2_5),
        pm10: value(&raw.hourly.pm10),
        ozone: value(&raw.hourly.ozone),
        grass_pollen: value(&raw.hourly.grass_pollen),
        birch_pollen: value(&raw.hourly.birch_pollen),
        ragweed_pollen: value(&raw.hourly.ragweed_pollen),
    })
}

/// What the sky looks like, for the picture behind the forecast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sky {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

/// WMO weather codes, as Open-Meteo gives them.
pub fn sky(code: u8) -> Sky {
    match code {
        0 => Sky::Clear,
        1 | 2 => Sky::PartlyCloudy,
        3 => Sky::Cloudy,
        45 | 48 => Sky::Fog,
        51..=57 => Sky::Drizzle,
        61..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95..=99 => Sky::Thunder,
        _ => Sky::Cloudy,
    }
}

pub fn describe(code: u8) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 => "Fog",
        48 => "Freezing fog",
        51 => "Light drizzle",
        53 => "Drizzle",
        55 => "Heavy drizzle",
        56 | 57 => "Freezing drizzle",
        61 => "Light rain",
        63 => "Rain",
        65 => "Heavy rain",
        66 | 67 => "Freezing rain",
        71 => "Light snow",
        73 => "Snow",
        75 => "Heavy snow",
        77 => "Snow grains",
        80 => "Light showers",
        81 => "Showers",
        82 => "Heavy showers",
        85 => "Snow showers",
        86 => "Heavy snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        _ => "Unknown",
    }
}

/// "Mon" for `2026-12-14`.
pub fn weekday(date: &str) -> &'static str {
    let mut parts = date.split('-').filter_map(|p| p.parse::<i64>().ok());
    let (Some(mut y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else { return "" };
    // Sakamoto's method.
    const T: [i64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    if m < 3 {
        y -= 1;
    }
    let Some(t) = T.get((m - 1).clamp(0, 11) as usize) else { return "" };
    let index = (y + y / 4 - y / 100 + y / 400 + t + d).rem_euclid(7);
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][index as usize]
}

/// `15:00` as the clock shows it: `3 PM` on a 12-hour clock.
pub fn hour_label(time: &str, clock_24h: bool) -> String {
    let (h, m) = time.split_once(':').unwrap_or((time, "00"));
    let h: u32 = h.parse().unwrap_or(0);
    if clock_24h {
        return format!("{h:02}:{m}");
    }
    let twelve = if h % 12 == 0 { 12 } else { h % 12 };
    let half = if h < 12 { "AM" } else { "PM" };
    if m == "00" { format!("{twelve} {half}") } else { format!("{twelve}:{m} {half}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_real_forecast() {
        let f = parse(include_str!("../tests/forecast-oslo.json")).unwrap();
        assert_eq!(f.now.temperature, -6.4);
        assert_eq!((f.now.code, f.now.day), (0, false));
        assert_eq!(f.temperature_unit, "°C");
        assert_eq!(f.days.len(), 7);
        assert_eq!(f.days[1].code, 73);
        assert_eq!(f.days[0].sunrise, "09:10");
        assert_eq!(f.hours.len(), 24);
        // Starts at the current hour (03:45 → 03:00), not at midnight.
        assert_eq!(f.hours[0].time, "03:00");
        assert!(parse("{\"error\":true}").is_err());
    }

    #[test]
    fn reads_a_place_search() {
        let places = parse_search(include_str!("../tests/search-oslo.json")).unwrap();
        assert_eq!(places[0].region, "Oslo, Norway");
        assert_eq!(places[1].region, "Oslo, Minnesota, United States");
        assert!(parse_search("{\"generationtime_ms\":0.1}").unwrap().is_empty());
        assert_eq!(search_url(" São Paulo"), "https://geocoding-api.open-meteo.com/v1/search?name=S%C3%A3o%20Paulo&count=8&language=en&format=json");
    }

    #[test]
    fn heads_ups_come_once_per_kind_and_day() {
        let place = Place { name: "Oslo".into(), region: "Oslo, Norway".into(), latitude: 59.91273, longitude: 10.74609 };
        let body = include_str!("../tests/forecast-oslo.json").to_string();
        let saved = Saved { place, fahrenheit: false, fetched: 0, body, air_quality_body: None };
        let notices = alerts(&saved);
        // Every hour of this Oslo night is below freezing: one frost notice, keyed by day.
        let frost: Vec<_> = notices.iter().filter(|(key, _)| key.starts_with("frost:")).collect();
        assert_eq!(frost.len(), 1);
        assert!(frost[0].0.ends_with(&parse(&saved.body).unwrap().now.time[..10]), "{}", frost[0].0);
        assert!(frost[0].1.contains("03:00"), "{}", frost[0].1);
    }

    #[test]
    fn codes_days_and_hours() {
        assert_eq!(sky(0), Sky::Clear);
        assert_eq!(sky(73), Sky::Snow);
        assert_eq!(sky(81), Sky::Rain);
        assert_eq!(sky(96), Sky::Thunder);
        assert_eq!(describe(45), "Fog");
        assert_eq!(weekday("2026-12-13"), "Sun");
        assert_eq!(weekday("2024-02-29"), "Thu");
        assert_eq!(hour_label("15:00", false), "3 PM");
        assert_eq!(hour_label("00:00", false), "12 AM");
        assert_eq!(hour_label("09:10", true), "09:10");
        let place = Place { name: "Oslo".into(), region: "Oslo, Norway".into(), latitude: 59.91273, longitude: 10.74609 };
        assert!(forecast_url(&place, true).contains("latitude=59.9127&longitude=10.7461") && forecast_url(&place, true).ends_with("wind_speed_unit=mph&precipitation_unit=inch"));
    }
}
