//! An offline gazetteer. The data is compiled in: every `GeoNames` place with at least 1 000
//! inhabitants, with its region and country, and the English and the German name of each
//! (<https://www.geonames.org/>, CC BY 4.0). `scripts/geodata/generate.py` builds the file;
//! `data/geodata.lock.json` records its sources. Nothing is read, downloaded or sent at run
//! time, and a coordinate never leaves the process.
//!
//! [`shared`] decodes the data on first use (about [`Gazetteer::heap_bytes`] of memory) and
//! [`Gazetteer::locate`] finds the place of a coordinate:
//!
//! - a place covers the area around it that grows with its inhabitants (about 9 m per
//!   square root of them, from 3 to 25 km: Munich 11 km, Berlin 17 km, a town of 20 000 3 km).
//!   A coordinate inside the cover of one or more places gives the one it lies most inside of
//!   (its distance as a share of its cover), so the edge of a big city is the city and a small
//!   town beside it is itself;
//! - else the nearest place within [`CITY_KM`] gives its city, region and country, but only its
//!   city when the places within [`CITY_KM`] lie in more than one country: a wrong country is
//!   worse than none;
//! - between [`CITY_KM`] and [`AREA_KM`] it gives region and country only when every place
//!   within [`AREA_KM`] lies in one country;
//! - otherwise nothing: at sea or far from any town there is no wrong answer.

use std::io::Read;
use std::sync::OnceLock;

/// The compressed data, built by `scripts/geodata/generate.py`.
const DATA: &[u8] = include_bytes!("../data/places.bin.gz");
/// The compressed world map, built by `scripts/geodata/basemap.py`.
const WORLD_DATA: &[u8] = include_bytes!("../data/world.geojson.gz");
/// The largest decoded size accepted, a guard against a damaged file.
const MAX_DECODED: u64 = 64 << 20;
/// A place this near gives a city.
pub const CITY_KM: f64 = 15.0;
/// Beyond this nothing is found.
pub const AREA_KM: f64 = 50.0;
/// Kilometres of cover per square root of inhabitants.
const COVER_PER_ROOT: f64 = 0.009;
/// The smallest cover of a place.
const MIN_COVER_KM: f64 = 3.0;
/// The largest cover of a place.
const MAX_COVER_KM: f64 = 25.0;
/// Units per degree in the data.
const UNIT: f64 = 1000.0;
const UNIT_I: i32 = 1000;
const EARTH_KM: f64 = 6371.0;

/// An English and a German name; `de` equals `en` where the two are the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names<'a> {
    /// The English (international) name.
    pub en: &'a str,
    /// The German name.
    pub de: &'a str,
}

/// A country.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Country<'a> {
    /// The ISO 3166-1 alpha-2 code.
    pub code: &'a str,
    /// The names.
    pub names: Names<'a>,
}

/// What a coordinate resolves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place<'a> {
    /// The `GeoNames` id of the place that named it. [`Gazetteer::resolve`] gives that place's
    /// own names again in both languages, but always with city, region and country: a lookup
    /// leaves out the region and country beside a border and the city beyond [`CITY_KM`], so
    /// what a lookup found is only what it returned, and a caller that stores it keeps the
    /// parts it was given and takes names from `resolve` for those parts alone.
    pub geoname: u32,
    /// The city, only when a place covers the coordinate or lies within [`CITY_KM`].
    pub city: Option<Names<'a>>,
    /// The region (state, province), when `GeoNames` names one and the country is certain.
    pub region: Option<Names<'a>>,
    /// The country, when it is certain.
    pub country: Option<Country<'a>>,
}

/// The version of the data and of the lookup rules. A photo stores the version its place was
/// found with; raise it with any change of either, and the places are found again.
pub const VERSION: i16 = 1;

/// The decoded data.
#[derive(Debug)]
pub struct Gazetteer {
    text: Vec<u8>,
    countries: Vec<CountryRow>,
    regions: Vec<Region>,
    lat: Vec<i32>,
    lon: Vec<i32>,
    geoname: Vec<u32>,
    population: Vec<u32>,
    country: Vec<u16>,
    region: Vec<u16>,
    en: Vec<u32>,
    de: Vec<u32>,
    by_id: Vec<u32>,
}

#[derive(Debug)]
struct CountryRow {
    iso: Span,
    en: Span,
    de: Span,
}

#[derive(Debug)]
struct Region {
    en: Span,
    de: Span,
}

type Span = (u32, u32);

/// The data could not be decoded. The shipped file cannot cause it; a test decodes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamagedData;

impl std::fmt::Display for DamagedData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the gazetteer data is damaged")
    }
}

impl std::error::Error for DamagedData {}

/// The shared gazetteer, decoded on first use; `None` only if the compiled-in data is damaged.
#[must_use]
pub fn shared() -> Option<&'static Gazetteer> {
    static SHARED: OnceLock<Option<Gazetteer>> = OnceLock::new();
    SHARED
        .get_or_init(|| Gazetteer::from_gzip(DATA).ok())
        .as_ref()
}

/// The world map: a `GeoJSON` `FeatureCollection` (RFC 7946) of land, lakes, borders and big
/// towns, built by `scripts/geodata/basemap.py` from Natural Earth (public domain) and the
/// `GeoNames` places. Unpacked on first use; `None` only if the compiled-in data is damaged.
#[must_use]
pub fn world() -> Option<&'static [u8]> {
    static WORLD: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    WORLD
        .get_or_init(|| {
            let mut text = Vec::new();
            flate2::read::GzDecoder::new(WORLD_DATA)
                .take(MAX_DECODED)
                .read_to_end(&mut text)
                .ok()?;
            text.shrink_to_fit();
            Some(text)
        })
        .as_deref()
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn varint(&mut self) -> Result<u64, DamagedData> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.bytes.get(self.at).ok_or(DamagedData)?;
            self.at += 1;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(DamagedData)
    }

    fn small<T: TryFrom<u64>>(&mut self) -> Result<T, DamagedData> {
        T::try_from(self.varint()?).map_err(|_| DamagedData)
    }

    /// A newline-ended string; its span in the buffer.
    fn string(&mut self) -> Result<Span, DamagedData> {
        let rest = self.bytes.get(self.at..).ok_or(DamagedData)?;
        let length = rest.iter().position(|&b| b == b'\n').ok_or(DamagedData)?;
        let start = u32::try_from(self.at).map_err(|_| DamagedData)?;
        self.at += length + 1;
        let end = u32::try_from(self.at - 1).map_err(|_| DamagedData)?;
        Ok((start, end))
    }
}

impl Gazetteer {
    /// Decodes gzip data in the format of `scripts/geodata/generate.py`.
    ///
    /// # Errors
    ///
    /// [`DamagedData`] when it is not that format.
    pub fn from_gzip(compressed: &[u8]) -> Result<Self, DamagedData> {
        let mut text = Vec::new();
        flate2::read::GzDecoder::new(compressed)
            .take(MAX_DECODED)
            .read_to_end(&mut text)
            .map_err(|_| DamagedData)?;
        text.shrink_to_fit();
        let mut reader = Reader {
            bytes: &text,
            at: 0,
        };
        let magic = reader.string()?;
        if text.get(magic.0 as usize..magic.1 as usize) != Some(b"SGEO2") {
            return Err(DamagedData);
        }
        let countries_len: usize = reader.small()?;
        let mut countries = Vec::with_capacity(countries_len.min(1024));
        for _ in 0..countries_len {
            countries.push(CountryRow {
                iso: reader.string()?,
                en: reader.string()?,
                de: reader.string()?,
            });
        }
        let regions_len: usize = reader.small()?;
        let mut regions = Vec::with_capacity(regions_len.min(1 << 16));
        for _ in 0..regions_len {
            let country: u16 = reader.small()?;
            if usize::from(country) >= countries.len() {
                return Err(DamagedData);
            }
            let _code = reader.string()?;
            regions.push(Region {
                en: reader.string()?,
                de: reader.string()?,
            });
        }
        let places: usize = reader.small()?;
        let cap = places.min(1 << 22);
        let (mut lat, mut lon) = (Vec::with_capacity(cap), Vec::with_capacity(cap));
        let mut previous = -90 * UNIT_I;
        for _ in 0..places {
            let delta: i32 = reader.small()?;
            previous = previous.checked_add(delta).ok_or(DamagedData)?;
            lat.push(previous);
        }
        for _ in 0..places {
            let zigzag = reader.varint()?;
            let value = i64::try_from(zigzag >> 1).map_err(|_| DamagedData)?
                ^ -i64::try_from(zigzag & 1).map_err(|_| DamagedData)?;
            lon.push(i32::try_from(value).map_err(|_| DamagedData)?);
        }
        let mut geoname = Vec::with_capacity(cap);
        for _ in 0..places {
            geoname.push(reader.small()?);
        }
        let mut country = Vec::with_capacity(cap);
        for _ in 0..places {
            let index: u16 = reader.small()?;
            if usize::from(index) >= countries.len() {
                return Err(DamagedData);
            }
            country.push(index);
        }
        let mut region = Vec::with_capacity(cap);
        for _ in 0..places {
            let index: u16 = reader.small()?;
            if usize::from(index) > regions.len() {
                return Err(DamagedData);
            }
            region.push(index);
        }
        let mut population = Vec::with_capacity(cap);
        for _ in 0..places {
            population.push(reader.small()?);
        }
        let (mut en, mut de) = (Vec::with_capacity(cap), Vec::with_capacity(cap));
        for _ in 0..places {
            en.push(reader.string()?.0);
        }
        for _ in 0..places {
            de.push(reader.string()?.0);
        }
        let mut by_id: Vec<u32> = (0..u32::try_from(places).map_err(|_| DamagedData)?).collect();
        by_id.sort_unstable_by_key(|&i| geoname[i as usize]);
        Ok(Self {
            text,
            countries,
            regions,
            lat,
            lon,
            geoname,
            population,
            country,
            region,
            en,
            de,
            by_id,
        })
    }

    /// The number of places.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lat.len()
    }

    /// Whether there are no places.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lat.is_empty()
    }

    /// An estimate of the memory the decoded data holds, in bytes.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.text.capacity()
            + self.len() * (4 * 7 + 2 * 2)
            + self.countries.len() * 24
            + self.regions.len() * 20
    }

    fn slice(&self, (start, end): Span) -> &str {
        self.text
            .get(start as usize..end as usize)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .unwrap_or_default()
    }

    /// The name starting at `start`, which a column of single-line strings ends at the next newline.
    fn line(&self, start: u32) -> &str {
        let bytes = self.text.get(start as usize..).unwrap_or_default();
        let length = bytes
            .iter()
            .position(|&b| b == b'\n')
            .unwrap_or(bytes.len());
        std::str::from_utf8(&bytes[..length]).unwrap_or_default()
    }

    /// The place at `index`: its city, region and country, or less where the coordinate
    /// leaves the country in doubt.
    fn place(&self, index: usize, certain_country: bool) -> Place<'_> {
        let country = &self.countries[usize::from(self.country[index])];
        let region = self.regions.get(usize::from(self.region[index]));
        Place {
            geoname: self.geoname[index],
            city: Some(names(self.line(self.en[index]), self.line(self.de[index]))),
            region: region
                .filter(|_| certain_country)
                .map(|r| names(self.slice(r.en), self.slice(r.de))),
            country: certain_country.then(|| Country {
                code: self.slice(country.iso),
                names: names(self.slice(country.en), self.slice(country.de)),
            }),
        }
    }

    /// The place of a stored `geoname` id again, with its city, region and country.
    #[must_use]
    pub fn resolve(&self, geoname: u32) -> Option<Place<'_>> {
        let at = self
            .by_id
            .binary_search_by_key(&geoname, |&i| self.geoname[i as usize])
            .ok()?;
        Some(self.place(self.by_id[at] as usize, true))
    }

    /// The place of a coordinate, by the rules in the crate documentation; `None` for an
    /// invalid coordinate.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a checked coordinate times 1000 fits an i32"
    )]
    pub fn locate(&self, latitude: f64, longitude: f64) -> Option<Place<'_>> {
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            return None;
        }
        // One degree of latitude is about 111 km: the band that can hold a place in range.
        let band = ((AREA_KM / 111.0) * UNIT).ceil() as i32 + 1;
        let centre = (latitude * UNIT).round() as i32;
        let first = self.lat.partition_point(|&lat| lat < centre - band);
        let mut nearest: Option<(f64, usize)> = None;
        // The place the coordinate lies most inside the cover of: smallest distance share.
        let mut covering: Option<(f64, usize)> = None;
        // The widest longitude gap that can still hold a place in range at this latitude.
        let reach = (AREA_KM / (111.0 * latitude.to_radians().cos().max(0.01)) + 0.01).min(180.0);
        let mut country = None;
        let mut mixed = false;
        let mut near_country = None;
        let mut near_mixed = false;
        for index in first..self.lat.len() {
            if self.lat[index] > centre + band {
                break;
            }
            let place_longitude = f64::from(self.lon[index]) / UNIT;
            let gap = (place_longitude - longitude).abs();
            if gap.min(360.0 - gap) > reach {
                continue;
            }
            let distance = distance_km(
                latitude,
                longitude,
                f64::from(self.lat[index]) / UNIT,
                place_longitude,
            );
            if distance > AREA_KM {
                continue;
            }
            match country {
                None => country = Some(self.country[index]),
                Some(seen) if seen != self.country[index] => mixed = true,
                Some(_) => {}
            }
            if distance <= CITY_KM {
                match near_country {
                    None => near_country = Some(self.country[index]),
                    Some(seen) if seen != self.country[index] => near_mixed = true,
                    Some(_) => {}
                }
            }
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, index));
            }
            let cover = cover_km(self.population[index]);
            if distance <= cover && covering.is_none_or(|(best, _)| distance / cover < best) {
                covering = Some((distance / cover, index));
            }
        }
        if let Some((_, index)) = covering {
            return Some(self.place(index, true));
        }
        let (distance, index) = nearest?;
        if distance <= CITY_KM {
            Some(self.place(index, !near_mixed))
        } else if mixed {
            None
        } else {
            Some(Place {
                city: None,
                ..self.place(index, true)
            })
        }
    }
}

/// How far around a place of `population` inhabitants it covers, in kilometres.
fn cover_km(population: u32) -> f64 {
    (COVER_PER_ROOT * f64::from(population).sqrt()).clamp(MIN_COVER_KM, MAX_COVER_KM)
}

fn names<'a>(en: &'a str, de: &'a str) -> Names<'a> {
    Names {
        en,
        de: if de.is_empty() { en } else { de },
    }
}

/// The great-circle distance between two coordinates, in kilometres.
fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let (dp, dl) = ((lat2 - lat1).to_radians(), (lon2 - lon1).to_radians());
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_KM * a.sqrt().asin()
}

#[cfg(test)]
mod tests;
