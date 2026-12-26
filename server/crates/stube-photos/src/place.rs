//! The place of a photo's coordinates, from the data compiled into the server
//! (`photos-search-places`). No coordinate leaves the process.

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

/// The English name of the country of the place stored with a photo, from the shipped data.
pub(crate) fn country_name(geoname: Option<i32>) -> Option<String> {
    let place = stube_geo::shared()?.resolve(u32::try_from(geoname?).ok()?)?;
    Some(place.country?.names.en.to_owned())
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
}
