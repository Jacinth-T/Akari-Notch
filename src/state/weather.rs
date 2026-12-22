//! Weather via Open-Meteo & IP geolocation (`src/features/weather/store.ts`).

use std::time::Duration;

use serde::Deserialize;

use crate::gfx::IconId;
use crate::state::WeatherPlace;

#[derive(Clone, Debug)]
pub struct CurrentWeather {
    pub temp: f64,
    pub feels: f64,
    pub code: i32,
    pub wind: f64,
    pub day: bool,
}

#[derive(Clone, Debug)]
pub struct DailyForecast {
    pub date: String,
    pub code: i32,
    pub max: f64,
    pub min: f64,
    pub rain: i32,
}

#[derive(Clone, Debug)]
pub struct Forecast {
    pub current: CurrentWeather,
    pub daily: Vec<DailyForecast>,
}

#[derive(Clone, Debug)]
pub struct PlaceCandidate {
    pub name: String,
    pub detail: String,
    pub lat: f64,
    pub lon: f64,
}

pub fn describe(code: i32, day: bool) -> (IconId, &'static str) {
    match code {
        0 => (if day { IconId::Sun } else { IconId::Moon }, "Clear"),
        1 => (if day { IconId::CloudSun } else { IconId::CloudMoon }, "Mostly clear"),
        2 => (if day { IconId::CloudSun } else { IconId::CloudMoon }, "Partly cloudy"),
        3 => (IconId::Cloud, "Overcast"),
        4..=48 => (IconId::CloudFog, "Fog"),
        49..=57 => (IconId::CloudRain, "Drizzle"),
        58..=67 | 80..=82 => (IconId::CloudRain, "Rain"),
        68..=77 | 85..=86 => (IconId::CloudSnow, "Snow"),
        _ => (IconId::CloudLightning, "Thunderstorm"),
    }
}

pub async fn fetch_forecast(lat: f64, lon: f64) -> Result<Forecast, String> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,apparent_temperature,weather_code,wind_speed_10m,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=7"
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let val: serde_json::Value = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let c = &val["current"];
    let current = CurrentWeather {
        temp: c["temperature_2m"].as_f64().unwrap_or(0.0),
        feels: c["apparent_temperature"].as_f64().unwrap_or(0.0),
        code: c["weather_code"].as_i64().unwrap_or(0) as i32,
        wind: c["wind_speed_10m"].as_f64().unwrap_or(0.0),
        day: c["is_day"].as_i64().unwrap_or(1) != 0,
    };

    let d = &val["daily"];
    let times = d["time"].as_array().cloned().unwrap_or_default();
    let codes = d["weather_code"].as_array().cloned().unwrap_or_default();
    let maxs = d["temperature_2m_max"].as_array().cloned().unwrap_or_default();
    let mins = d["temperature_2m_min"].as_array().cloned().unwrap_or_default();
    let rains = d["precipitation_probability_max"].as_array().cloned().unwrap_or_default();

    let mut daily = Vec::with_capacity(times.len());
    for i in 0..times.len() {
        daily.push(DailyForecast {
            date: times[i].as_str().unwrap_or("").to_string(),
            code: codes.get(i).and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            max: maxs.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0),
            min: mins.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0),
            rain: rains.get(i).and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        });
    }
    Ok(Forecast { current, daily })
}

#[derive(Deserialize)]
struct GeoSearchResp {
    results: Option<Vec<GeoSearchItem>>,
}

#[derive(Deserialize)]
struct GeoSearchItem {
    name: String,
    admin1: Option<String>,
    country: Option<String>,
    latitude: f64,
    longitude: f64,
}

pub async fn search_places(query: &str) -> Result<Vec<PlaceCandidate>, String> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;
    let resp: GeoSearchResp = client
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", q), ("count", "4"), ("language", "en")])
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp
        .results
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let mut parts = Vec::new();
            if let Some(a) = r.admin1.filter(|s| !s.is_empty()) { parts.push(a); }
            if let Some(c) = r.country.filter(|s| !s.is_empty()) { parts.push(c); }
            PlaceCandidate {
                name: r.name,
                detail: parts.join(", "),
                lat: r.latitude,
                lon: r.longitude,
            }
        })
        .collect())
}

pub async fn place_from_ip() -> Option<WeatherPlace> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    for url in ["https://get.geojs.io/v1/ip/geo.json", "https://ipwho.is/"] {
        let Ok(resp) = client.get(url).send().await else { continue };
        let Ok(v) = resp.json::<serde_json::Value>().await else { continue };
        let Some(city) = v["city"].as_str().filter(|s| !s.is_empty()) else { continue };
        let lat = v["latitude"]
            .as_f64()
            .or_else(|| v["latitude"].as_str().and_then(|s| s.parse().ok()));
        let lon = v["longitude"]
            .as_f64()
            .or_else(|| v["longitude"].as_str().and_then(|s| s.parse().ok()));
        if let (Some(lat), Some(lon)) = (lat, lon) {
            if lat.is_finite() && lon.is_finite() {
                return Some(WeatherPlace {
                    name: city.to_string(),
                    lat,
                    lon,
                    auto: true,
                });
            }
        }
    }
    None
}
