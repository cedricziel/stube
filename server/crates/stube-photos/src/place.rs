//! The place of a photo's coordinates, from the data compiled into the server
//! (`photos-search-places`). No coordinate leaves the process.

use stube_geo::Names;
use stube_sdk::Language;

/// What is stored with a photo: names in English, the country as its ISO 3166-1 alpha-2 code
/// (design D10), the `GeoNames` id of the place that named it, and the version of the data and
/// rules it was found with.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Stored {
    pub(crate) city: Option<String>,
    pub(crate) region: Option<String>,
    pub(crate) country: Option<String>,
    pub(crate) geoname: Option<i32>,
}

/// The version stored with every place found, the one of the shipped data and rules.
pub(crate) const VERSION: i16 = stube_geo::VERSION;

/// The place of a coordinate; nothing where none qualifies.
pub(crate) fn find(latitude: f64, longitude: f64) -> Stored {
    let Some(place) =
        stube_geo::shared().and_then(|gazetteer| gazetteer.locate(latitude, longitude))
    else {
        return Stored::default();
    };
    Stored {
        city: place.city.map(|city| city.en.to_owned()),
        region: place.region.map(|region| region.en.to_owned()),
        country: place.country.map(|country| country.code.to_owned()),
        geoname: i32::try_from(place.geoname).ok(),
    }
}

/// The place stored with a photo in the language of the reader: its city, region and the name
/// of its country, and only the parts that are stored, because the place that named them can
/// have more. The names come from the shipped data; a part that it does not know keeps the
/// stored English name, and a country without one has only its code.
pub(crate) fn said_in(
    stored: Stored,
    language: Language,
) -> (Option<String>, Option<String>, Option<String>) {
    let known = stored
        .geoname
        .and_then(|geoname| u32::try_from(geoname).ok())
        .and_then(|geoname| stube_geo::shared()?.resolve(geoname));
    let name = |names: Names<'_>| {
        let name = if language.is_german() {
            names.de
        } else {
            names.en
        };
        name.to_owned()
    };
    let named = |stored: Option<String>, names: Option<Names<'_>>| {
        stored.map(|stored| names.map_or(stored, name))
    };
    let country = known
        .and_then(|place| place.country)
        .map(|found| found.names);
    (
        named(stored.city, known.and_then(|place| place.city)),
        named(stored.region, known.and_then(|place| place.region)),
        stored.country.and(country).map(name),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coordinate_gets_english_names_and_the_country_code() {
        assert_eq!(
            find(48.1374, 11.5755),
            Stored {
                city: Some("Munich".to_owned()),
                region: Some("Bavaria".to_owned()),
                country: Some("DE".to_owned()),
                geoname: Some(2_867_714),
            }
        );
    }

    #[test]
    fn the_sea_has_no_place_and_the_fields_beside_a_border_no_country() {
        assert_eq!(find(56.0, 3.0), Stored::default());
        let fields = find(47.66, 9.26);
        assert!(fields.city.is_some());
        assert_eq!((fields.region, fields.country), (None, None));
    }

    #[test]
    fn a_place_is_said_in_the_language_of_the_reader() {
        let text = |name: &str| Some(name.to_owned());
        let munich = find(48.1374, 11.5755);
        for (language, city, region, country) in [
            (Language::German, "München", "Bayern", "Deutschland"),
            (Language::GermanFormal, "München", "Bayern", "Deutschland"),
            (Language::English, "Munich", "Bavaria", "Germany"),
        ] {
            let said = said_in(munich.clone(), language);
            assert_eq!(said, (text(city), text(region), text(country)));
        }
        // Beside a border only the city is stored, and nothing is added to it.
        let city = Stored {
            region: None,
            country: None,
            ..munich.clone()
        };
        let said = said_in(city, Language::German);
        assert_eq!(said, (text("München"), None, None));
        // Without an id, or with one that the data does not know, the stored names stay.
        for geoname in [None, Some(0), Some(-1)] {
            let old = Stored {
                geoname,
                ..munich.clone()
            };
            let said = said_in(old, Language::German);
            assert_eq!(said, (text("Munich"), text("Bavaria"), None));
        }
    }
}
