//! Server catalog: countries, cities and servers joined together, plus lookups
//! and a local fallback recommendation when the API recommendation fails.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::model::{City, Country, Server};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub countries: Vec<CountryEntry>,
    pub servers: Vec<Server>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CountryEntry {
    pub id: u64,
    pub code: String,
    pub name: String,
    /// Weighted centroid of the cities (by server count), for the map.
    pub latitude: f64,
    pub longitude: f64,
    pub cities: Vec<CityEntry>,
    pub server_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CityEntry {
    pub id: u64,
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    /// Usable WireGuard servers in this city.
    pub server_count: u32,
    /// Average load of online servers, in percent.
    pub average_load: Option<u8>,
    pub has_p2p: bool,
    pub virtual_location: bool,
}

impl Catalog {
    /// Joins countries and servers. Cities and countries without any usable
    /// WireGuard server are dropped.
    pub fn build(countries: Vec<Country>, servers: Vec<Server>) -> Self {
        let mut by_city: HashMap<u64, Vec<&Server>> = HashMap::new();
        for s in &servers {
            if let Some(city) = s.city_id {
                by_city.entry(city).or_default().push(s);
            }
        }
        let mut entries: Vec<CountryEntry> = countries
            .into_iter()
            .filter_map(|c| country_entry(c, &by_city))
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Self {
            countries: entries,
            servers,
        }
    }

    /// Finds a country by ISO code or by name (case and accent insensitive).
    pub fn find_country(&self, query: &str) -> Option<&CountryEntry> {
        let q = normalize(query);
        self.countries
            .iter()
            .find(|c| c.code.eq_ignore_ascii_case(query.trim()) || normalize(&c.name) == q)
    }

    pub fn find_city<'a>(
        &'a self,
        country: &'a CountryEntry,
        query: &str,
    ) -> Option<&'a CityEntry> {
        let q = normalize(query);
        country.cities.iter().find(|c| normalize(&c.name) == q)
    }

    /// Finds a server by short name (`fr1282`) or full hostname.
    pub fn find_server(&self, query: &str) -> Option<&Server> {
        let q = query.trim().to_ascii_lowercase();
        self.servers
            .iter()
            .find(|s| s.hostname == q || s.short_name() == q)
    }

    /// Local fallback when `/v1/servers/recommendations` is unavailable: the
    /// least loaded online servers matching the filter.
    pub fn least_loaded(
        &self,
        country_code: Option<&str>,
        city_id: Option<u64>,
        p2p: bool,
        limit: usize,
    ) -> Vec<&Server> {
        let mut candidates: Vec<&Server> = self
            .servers
            .iter()
            .filter(|s| s.online)
            .filter(|s| !p2p || s.p2p)
            .filter(|s| city_id.is_none_or(|id| s.city_id == Some(id)))
            .filter(|s| {
                country_code.is_none_or(|cc| {
                    s.country_code
                        .as_deref()
                        .is_some_and(|sc| sc.eq_ignore_ascii_case(cc))
                })
            })
            .collect();
        candidates.sort_by_key(|s| (s.load, s.id));
        candidates.truncate(limit);
        candidates
    }
}

fn country_entry(country: Country, by_city: &HashMap<u64, Vec<&Server>>) -> Option<CountryEntry> {
    let cities: Vec<CityEntry> = country
        .cities
        .into_iter()
        .filter_map(|c| city_entry(c, by_city))
        .collect();
    if cities.is_empty() {
        return None;
    }
    let total: u32 = cities.iter().map(|c| c.server_count).sum();
    let weight = f64::from(total.max(1));
    let latitude = cities
        .iter()
        .map(|c| c.latitude * f64::from(c.server_count))
        .sum::<f64>()
        / weight;
    let longitude = cities
        .iter()
        .map(|c| c.longitude * f64::from(c.server_count))
        .sum::<f64>()
        / weight;
    Some(CountryEntry {
        id: country.id,
        code: country.code,
        name: country.name,
        latitude,
        longitude,
        cities,
        server_count: total,
    })
}

fn city_entry(city: City, by_city: &HashMap<u64, Vec<&Server>>) -> Option<CityEntry> {
    let servers = by_city.get(&city.id)?;
    let online: Vec<&&Server> = servers.iter().filter(|s| s.online).collect();
    let average_load = if online.is_empty() {
        None
    } else {
        let sum: u32 = online.iter().map(|s| u32::from(s.load)).sum();
        let count = u32::try_from(online.len()).unwrap_or(u32::MAX);
        u8::try_from(sum / count).ok()
    };
    Some(CityEntry {
        id: city.id,
        name: city.name,
        latitude: city.latitude,
        longitude: city.longitude,
        server_count: u32::try_from(servers.len()).unwrap_or(u32::MAX),
        average_load,
        has_p2p: servers.iter().any(|s| s.p2p),
        virtual_location: servers.iter().all(|s| s.virtual_location),
    })
}

/// Lower case and strip the most common Latin diacritics, for name matching.
pub fn normalize(input: &str) -> String {
    input
        .trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'ç' | 'č' | 'ć' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ś' | 'š' | 'ș' | 'ş' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ł' => 'l',
            'ř' => 'r',
            'ť' | 'ț' => 't',
            'đ' | 'ď' => 'd',
            '-' | '_' => ' ',
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_strips_accents() {
        assert_eq!(normalize(" São Paulo "), "sao paulo");
        assert_eq!(normalize("Zürich"), "zurich");
        assert_eq!(normalize("Hong-Kong"), "hong kong");
    }
}
