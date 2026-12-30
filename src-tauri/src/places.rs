//! Names of places outside the window (tray menu, notifications), from the
//! catalog at hand and the country names the window saved in its language.

use app_core::catalog::Catalog;

use crate::store::{CountryNames, Store};
use crate::vpn::Vpn;

#[derive(Debug)]
pub struct Places {
    catalog: Option<Catalog>,
    names: CountryNames,
}

/// `fr1282.nordvpn.com` as `fr1282`.
pub fn short_name(hostname: &str) -> &str {
    hostname.split('.').next().unwrap_or(hostname)
}

impl Places {
    /// Never touches the network.
    pub fn load(vpn: &Vpn, store: &Store) -> Self {
        Self {
            catalog: vpn.known_catalog(),
            names: store.load_country_names(),
        }
    }

    fn country(&self, code: &str) -> Option<String> {
        if let Some(name) = self.names.get(code) {
            return Some(name.clone());
        }
        let c = self.catalog.as_ref()?;
        let country = c.countries.iter().find(|x| x.code == code)?;
        Some(country.name.clone())
    }

    /// `Marseille, France`
    pub fn of_server(&self, id: u64) -> Option<String> {
        let server = self.catalog.as_ref()?.servers.iter().find(|s| s.id == id)?;
        let country = self.country(server.country_code.as_deref()?)?;
        Some(match &server.city_name {
            Some(city) => format!("{city}, {country}"),
            None => country,
        })
    }

    /// The label of a saved place, or `None` if it is not in the catalog.
    pub fn of_key(&self, key: &str) -> Option<String> {
        let (kind, id) = key.split_once(':')?;
        let id: u64 = id.parse().ok()?;
        let catalog = self.catalog.as_ref()?;
        match kind {
            "country" => self.country(&catalog.countries.iter().find(|c| c.id == id)?.code),
            "city" => catalog.countries.iter().find_map(|c| {
                let city = c.cities.iter().find(|x| x.id == id)?;
                Some(format!("{}, {}", city.name, self.country(&c.code)?))
            }),
            "server" => {
                let server = catalog.servers.iter().find(|s| s.id == id)?;
                Some(format!(
                    "{} · {}",
                    short_name(&server.hostname),
                    self.of_server(id)?
                ))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_core::catalog::{CityEntry, CountryEntry};

    fn places(names: &[(&str, &str)]) -> Places {
        let city = CityEntry {
            id: 2,
            name: "Zurich".into(),
            latitude: 0.0,
            longitude: 0.0,
            server_count: 1,
            average_load: None,
            has_p2p: false,
            virtual_location: false,
        };
        Places {
            catalog: Some(Catalog {
                countries: vec![CountryEntry {
                    id: 209,
                    code: "CH".into(),
                    name: "Switzerland".into(),
                    latitude: 0.0,
                    longitude: 0.0,
                    cities: vec![city],
                    server_count: 1,
                }],
                servers: Vec::new(),
            }),
            names: names
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn labels_follow_the_language_of_the_window() {
        let en = places(&[]);
        assert_eq!(en.of_key("country:209").as_deref(), Some("Switzerland"));
        let fr = places(&[("CH", "Suisse")]);
        assert_eq!(fr.of_key("country:209").as_deref(), Some("Suisse"));
        assert_eq!(fr.of_key("city:2").as_deref(), Some("Zurich, Suisse"));
        assert_eq!(fr.of_key("city:9"), None);
        assert_eq!(fr.of_key("server:1"), None);
        assert_eq!(short_name("ch12.nordvpn.com"), "ch12");
    }
}
