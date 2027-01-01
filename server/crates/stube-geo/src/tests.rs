use super::*;
use std::io::Write;

fn varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn zigzag(value: i64) -> u64 {
    if value >= 0 {
        u64::try_from(value).unwrap() * 2
    } else {
        u64::try_from(-value).unwrap() * 2 - 1
    }
}

/// A place of 10 000 inhabitants: `(lat, lon, id, country, name, population)`.
type Sized<'a> = (i32, i32, u32, u16, &'a str, u32);

/// Data in the file format: two countries, `A` with region `R`, and the given places
/// `(lat, lon, id, country, name)` in units of 0.001 degree, sorted by latitude here.
fn data(places: &[(i32, i32, u32, u16, &str)]) -> Vec<u8> {
    let sized: Vec<Sized<'_>> = places
        .iter()
        .map(|&(lat, lon, id, country, name)| (lat, lon, id, country, name, 10_000))
        .collect();
    data_sized(&sized)
}

fn data_sized(places: &[Sized<'_>]) -> Vec<u8> {
    let mut places = places.to_vec();
    places.sort_by_key(|p| (p.0, p.1, p.2));
    let mut out = b"SGEO2\n".to_vec();
    varint(2, &mut out);
    out.extend(b"AA\nAland\nLand A\nBB\nBland\n\n");
    varint(1, &mut out);
    varint(0, &mut out);
    out.extend(b"01\nRegion\nBezirk\n");
    varint(places.len() as u64, &mut out);
    let mut previous = -90_000;
    for p in &places {
        varint(u64::try_from(p.0 - previous).unwrap(), &mut out);
        previous = p.0;
    }
    for p in &places {
        varint(zigzag(i64::from(p.1)), &mut out);
    }
    for p in &places {
        varint(u64::from(p.2), &mut out);
    }
    for p in &places {
        varint(u64::from(p.3), &mut out);
    }
    for p in &places {
        varint(u64::from(p.3 != 0), &mut out);
    }
    for p in &places {
        varint(u64::from(p.5), &mut out);
    }
    for p in &places {
        out.extend(p.4.as_bytes());
        out.push(b'\n');
    }
    for p in &places {
        out.extend(if p.4 == "Town" { "Stadt" } else { "" }.as_bytes());
        out.push(b'\n');
    }
    compressed(&out)
}

fn compressed(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn gazetteer(places: &[(i32, i32, u32, u16, &str)]) -> Gazetteer {
    Gazetteer::from_gzip(&data(places)).unwrap()
}

#[test]
fn a_place_within_fifteen_kilometres_gives_city_region_and_country() {
    let g = gazetteer(&[(50_000, 10_000, 7, 0, "Town")]);

    // 0.1 degree of latitude is 11 km.
    let place = g.locate(50.1, 10.0).unwrap();

    assert_eq!(place.geoname, 7);
    assert_eq!(
        place.city,
        Some(Names {
            en: "Town",
            de: "Stadt"
        })
    );
    assert_eq!(
        place.region,
        Some(Names {
            en: "Region",
            de: "Bezirk"
        })
    );
    assert_eq!(
        place.country,
        Some(Country {
            code: "AA",
            names: Names {
                en: "Aland",
                de: "Land A"
            }
        })
    );
}

fn sized_gazetteer(places: &[Sized<'_>]) -> Gazetteer {
    Gazetteer::from_gzip(&data_sized(places)).unwrap()
}

#[test]
fn a_big_place_covers_more_than_a_small_place_beside_it() {
    // 0.1 degree of latitude is 11 km. Big (3.6 million) covers 17 km, Small (40 000) 3 km.
    let g = sized_gazetteer(&[
        (50_000, 10_000, 1, 0, "Big", 3_600_000),
        (50_120, 10_000, 2, 0, "Small", 40_000),
    ]);

    // 10 km from Big and 3.3 km from Small: Small does not reach it, Big does.
    assert_eq!(g.locate(50.09, 10.0).unwrap().geoname, 1);
    // The centre of Small is Small, though Big covers it as well.
    assert_eq!(g.locate(50.12, 10.0).unwrap().geoname, 2);
    // 1 km beside Small, 14 km from Big: still Small, which it lies more inside of.
    assert_eq!(g.locate(50.13, 10.0).unwrap().geoname, 2);
    // 2 km from Small and 11 km from Big: Big.
    assert_eq!(g.locate(50.1, 10.0).unwrap().geoname, 1);
}

#[test]
fn between_two_big_places_the_one_the_coordinate_lies_more_inside_of() {
    // 22 km apart, 1 million inhabitants each: 9 km of cover.
    let g = sized_gazetteer(&[
        (50_000, 10_000, 1, 0, "One", 1_000_000),
        (50_200, 10_000, 2, 0, "Two", 1_000_000),
    ]);

    assert_eq!(g.locate(50.08, 10.0).unwrap().geoname, 1);
    assert_eq!(g.locate(50.12, 10.0).unwrap().geoname, 2);
    // Outside both covers the nearest place still names it.
    assert_eq!(g.locate(50.095, 10.0).unwrap().geoname, 1);
}

#[test]
fn between_fifteen_and_fifty_kilometres_only_region_and_country() {
    let g = gazetteer(&[(50_000, 10_000, 7, 0, "Town")]);

    // 0.3 degree is 33 km.
    let place = g.locate(50.3, 10.0).unwrap();

    assert_eq!(place.city, None);
    assert_eq!(place.region.map(|r| r.en), Some("Region"));
    assert_eq!(place.country.map(|c| c.code), Some("AA"));
}

#[test]
fn beyond_fifty_kilometres_nothing() {
    let g = gazetteer(&[(50_000, 10_000, 7, 0, "Town")]);

    assert_eq!(g.locate(50.6, 10.0), None);
    assert_eq!(g.locate(0.0, 0.0), None);
}

#[test]
fn a_gap_between_two_countries_gives_nothing_but_a_city_near_still_does() {
    // Two places 40 km apart in different countries; a point between is 20 km from both.
    let g = gazetteer(&[
        (50_000, 10_000, 1, 0, "Town"),
        (50_360, 10_000, 2, 1, "Other"),
    ]);

    assert_eq!(g.locate(50.18, 10.0), None);
    // 5 km from the second: its city.
    let near = g.locate(50.315, 10.0).unwrap();
    assert_eq!(near.geoname, 2);
    assert_eq!(near.country.map(|c| c.code), Some("BB"));
    assert_eq!(near.city.map(|c| c.en), Some("Other"));
    // A name without a German form is the same in both.
    assert_eq!(near.city.map(|c| c.de), Some("Other"));
}

#[test]
fn a_stored_id_resolves_again() {
    let g = gazetteer(&[
        (50_000, 10_000, 7, 0, "Town"),
        (-33_900, 151_200, 9, 1, "South"),
    ]);

    assert_eq!(g.resolve(9).unwrap().city.map(|c| c.en), Some("South"));
    assert_eq!(g.resolve(7).unwrap().country.map(|c| c.code), Some("AA"));
    assert_eq!(g.resolve(8), None);
    // The southern hemisphere and negative longitudes decode.
    assert_eq!(g.locate(-33.9, 151.2).unwrap().geoname, 9);
}

#[test]
fn an_invalid_coordinate_has_no_place() {
    let g = gazetteer(&[(50_000, 10_000, 7, 0, "Town")]);

    assert_eq!(g.locate(91.0, 0.0), None);
    assert_eq!(g.locate(f64::NAN, 0.0), None);
}

#[test]
fn damaged_data_is_refused() {
    let good = data(&[(50_000, 10_000, 7, 0, "Town")]);

    assert!(Gazetteer::from_gzip(b"not gzip").is_err());
    assert!(Gazetteer::from_gzip(&good[..good.len() / 2]).is_err());
}

type Summary<'a> = (
    Option<(&'a str, &'a str)>,
    Option<(&'a str, &'a str)>,
    &'a str,
    &'a str,
);

fn names(place: Option<Place<'_>>) -> Summary<'_> {
    let place = place.unwrap();
    (
        place.city.map(|c| (c.en, c.de)),
        place.region.map(|r| (r.en, r.de)),
        place.country.map_or("", |c| c.code),
        place.country.map_or("", |c| c.names.de),
    )
}

#[test]
fn the_shipped_data_names_the_cities_regions_and_countries_in_both_languages() {
    let g = shared().unwrap();

    assert_eq!(
        names(g.locate(48.1374, 11.5755)),
        (
            Some(("Munich", "München")),
            Some(("Bavaria", "Bayern")),
            "DE",
            "Deutschland"
        )
    );
    assert_eq!(
        names(g.locate(50.9375, 6.9603)),
        (
            Some(("Cologne", "Köln")),
            Some(("North Rhine-Westphalia", "Nordrhein-Westfalen")),
            "DE",
            "Deutschland"
        )
    );
    assert_eq!(
        names(g.locate(48.2082, 16.3738)),
        (
            Some(("Vienna", "Wien")),
            Some(("State of Vienna", "Bundesland Wien")),
            "AT",
            "Österreich"
        )
    );
    let rome = g.locate(41.9028, 12.4964).unwrap();
    assert_eq!(rome.city.map(|c| (c.en, c.de)), Some(("Rome", "Rom")));
    assert_eq!(
        rome.country.map(|c| (c.names.en, c.names.de)),
        Some(("Italy", "Italien"))
    );
}

#[test]
fn the_shipped_data_gives_nothing_at_sea_or_in_the_polar_waste() {
    let g = shared().unwrap();

    assert_eq!(g.locate(56.0, 3.0), None, "North Sea");
    assert_eq!(g.locate(-45.0, -140.0), None, "South Pacific");
    assert_eq!(g.locate(89.9, 0.0), None, "North Pole");
}

#[test]
fn the_shipped_data_is_whole() {
    let g = shared().unwrap();

    assert!(g.len() > 100_000, "{} places", g.len());
    // Every place resolves again by its id, in both hemispheres.
    for (lat, lon) in [
        (-33.8688, 151.2093),
        (35.6762, 139.6503),
        (-34.6037, -58.3816),
    ] {
        let place = g.locate(lat, lon).unwrap();
        assert_eq!(g.resolve(place.geoname), Some(place));
    }
}

#[test]
fn the_shipped_data_stays_small() {
    let g = shared().unwrap();

    // The file is about 2 MB compressed; decoded it must stay in single-digit megabytes.
    assert!(DATA.len() < 3 << 20, "{} bytes compressed", DATA.len());
    assert!(
        g.heap_bytes() < 12 << 20,
        "{} bytes in memory",
        g.heap_bytes()
    );
}

fn city_of(g: &Gazetteer, latitude: f64, longitude: f64) -> (&str, &str) {
    let place = g.locate(latitude, longitude).unwrap();
    let city = place.city.expect("a city");
    (city.en, city.de)
}

/// Where people take photos at the edge of a big city, the nearest dot on the map must not
/// name a village that the city has swallowed.
#[test]
fn the_shipped_data_names_the_big_city_at_its_edges_and_a_town_beside_it_itself() {
    let g = shared().unwrap();

    for (what, latitude, longitude, city) in [
        ("Marienplatz", 48.1374, 11.5755, ("Munich", "München")),
        ("Schwabing", 48.1620, 11.5870, ("Munich", "München")),
        ("Olympiapark", 48.1752, 11.5516, ("Munich", "München")),
        ("Kreuzberg", 52.4990, 13.4030, ("Berlin", "Berlin")),
        ("Spandau", 52.5350, 13.2000, ("Berlin", "Berlin")),
        ("Kölner Dom", 50.9413, 6.9583, ("Cologne", "Köln")),
        ("Prater", 48.2166, 16.3960, ("Vienna", "Wien")),
        ("Trastevere", 41.8896, 12.4700, ("Rome", "Rom")),
        ("Dachau", 48.2600, 11.4340, ("Dachau", "Dachau")),
        ("Potsdam", 52.3906, 13.0645, ("Potsdam", "Potsdam")),
        (
            "Garching",
            48.2497,
            11.6508,
            ("Garching", "Garching bei München"),
        ),
        (
            "Pullach",
            48.0667,
            11.5167,
            ("Pullach im Isartal", "Pullach im Isartal"),
        ),
        ("Mannheim", 49.4875, 8.4660, ("Mannheim", "Mannheim")),
        (
            "Ludwigshafen",
            49.4774,
            8.4452,
            ("Ludwigshafen am Rhein", "Ludwigshafen am Rhein"),
        ),
        ("Konstanz", 47.6633, 9.1753, ("Konstanz", "Konstanz")),
        (
            "Kreuzlingen",
            47.6500,
            9.1750,
            ("Kreuzlingen", "Kreuzlingen"),
        ),
    ] {
        assert_eq!(city_of(g, latitude, longitude), city, "{what}");
    }
}

/// Open country within reach of two countries names the nearest town and no country.
#[test]
fn fields_between_two_countries_get_the_town_and_no_country() {
    let g = shared().unwrap();

    // 6 km east of Konstanz (Germany) and Kreuzlingen (Switzerland), beyond both covers.
    let fields = g.locate(47.66, 9.26).unwrap();
    assert!(fields.city.is_some());
    assert_eq!((fields.region, fields.country), (None, None));
    // The same distance from Dachau has no foreign town in reach.
    let dachau = g.locate(48.26, 11.52).unwrap();
    assert_eq!(dachau.country.map(|c| c.code), Some("DE"));
    assert!(dachau.region.is_some());
}

#[test]
fn a_synthetic_border_names_the_town_and_no_country() {
    // Two small towns 12 km apart in different countries; a point 6 km from each is beyond
    // both covers and within 15 km of both.
    let g = gazetteer(&[
        (50_000, 10_000, 1, 0, "Town"),
        (50_108, 10_000, 2, 1, "Other"),
    ]);

    let place = g.locate(50.054, 10.0).unwrap();

    assert!(place.city.is_some());
    assert_eq!((place.region, place.country), (None, None));
    // Next to one of them, inside its cover, the country is certain.
    assert_eq!(
        g.locate(50.01, 10.0).unwrap().country.map(|c| c.code),
        Some("AA")
    );
}

#[test]
fn the_world_map_has_its_layers_and_the_names_of_the_big_towns() {
    let map: serde_json::Value = serde_json::from_slice(world().unwrap()).unwrap();

    let features = map["features"].as_array().unwrap();
    let kinds: Vec<_> = features
        .iter()
        .map(|feature| (&feature["id"], &feature["geometry"]["type"]))
        .map(|(id, kind)| (id.as_str().unwrap(), kind.as_str().unwrap()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("land", "MultiPolygon"),
            ("lakes", "MultiPolygon"),
            ("borders", "MultiLineString"),
            ("places", "MultiPoint"),
        ]
    );
    let towns = &features[3];
    let names = |language: &str| towns["properties"][language].as_array().unwrap().clone();
    let english = names("en");
    let munich = english.iter().position(|name| name == "Munich").unwrap();
    assert_eq!(names("de")[munich], "München");
    assert_eq!(
        towns["geometry"]["coordinates"][munich],
        serde_json::json!([11.57, 48.14])
    );
    for column in [names("de"), names("population")] {
        assert_eq!(column.len(), english.len());
    }
}
