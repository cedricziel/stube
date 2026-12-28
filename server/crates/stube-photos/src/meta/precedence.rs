//! Field precedence (design D4): per field the first source that states it wins, in the
//! order override, sidecar, embedded XMP, EXIF, video container, file name, file time. A
//! supplement sidecar only fills gaps: it ranks right after the video container.

use ::time::{OffsetDateTime, PrimitiveDateTime, UtcOffset};
use stube_xmp::Metadata as Xmp;

use crate::meta::{Geo, Taken, TakenSource, exif::ExifMeta, time, video::VideoMeta};

/// Descriptions cameras write instead of a caption; design D4 ignores them.
const CAMERA_JUNK: [&str; 3] = [
    "OLYMPUS DIGITAL CAMERA",
    "DIGITAL CAMERA",
    "MINOLTA DIGITAL CAMERA",
];

/// The member's overrides: design D4's first candidate, stored in `asset_overrides`.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct Overrides {
    /// A new description.
    pub description: Option<String>,
    /// A new wall clock for the capture time.
    pub taken_local: Option<PrimitiveDateTime>,
    /// The wall clock's offset from UTC, in minutes.
    pub tz_offset_min: Option<i16>,
    /// A new location; `location_cleared` distinguishes "not overridden" from "cleared".
    pub location: Option<Geo>,
    /// Whether the member cleared the location.
    pub location_cleared: bool,
}

/// A named face region for the photo-intelligence hook (design D13).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct NamedRegion {
    /// The person's name; never empty.
    pub name: String,
    /// The region's box, normalised to the image's size.
    pub area: stube_xmp::Area,
}

/// What the sources of one asset state, each optional but for the file itself.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Sources<'a> {
    /// The member's overrides.
    pub overrides: Option<&'a Overrides>,
    /// The XMP sidecar file in Files.
    pub sidecar: Option<&'a Xmp>,
    /// XMP embedded in the original.
    pub embedded: Option<&'a Xmp>,
    /// The original's EXIF.
    pub exif: Option<&'a ExifMeta>,
    /// The original's video container metadata.
    pub video: Option<&'a VideoMeta>,
    /// The file's name.
    pub file_name: &'a str,
    /// The file's modification time from the event.
    pub file_time: OffsetDateTime,
}

impl<'a> Sources<'a> {
    /// The sidecar that ranks before the original's own metadata.
    fn leading(&self) -> Option<&'a Xmp> {
        self.sidecar.filter(|xmp| !xmp.supplement)
    }

    /// The sidecar that only states what the original does not.
    fn supplement(&self) -> Option<&'a Xmp> {
        self.sidecar.filter(|xmp| xmp.supplement)
    }
}

impl Default for Sources<'_> {
    fn default() -> Self {
        Self {
            overrides: None,
            sidecar: None,
            embedded: None,
            exif: None,
            video: None,
            file_name: "",
            file_time: OffsetDateTime::UNIX_EPOCH,
        }
    }
}

/// The metadata Photos stores for one asset after precedence.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Resolved {
    /// The description, when some source states one worth keeping.
    pub description: Option<String>,
    /// The capture time; always known, since the file time is the last candidate.
    pub taken: Taken,
    /// The location.
    pub geo: Option<Geo>,
    /// The displayed width.
    pub width: Option<u32>,
    /// The displayed height.
    pub height: Option<u32>,
    /// The EXIF orientation.
    pub orientation: Option<u16>,
    /// The video's duration.
    pub duration_ms: Option<u32>,
    /// `Make`.
    pub make: Option<String>,
    /// `Model`.
    pub model: Option<String>,
    /// `LensModel`.
    pub lens: Option<String>,
    /// `FNumber`.
    pub f_number: Option<f64>,
    /// `ExposureTime`.
    pub exposure_s: Option<f64>,
    /// `ISO`.
    pub iso: Option<u32>,
    /// `FocalLengthIn35mmFilm`.
    pub focal_mm: Option<f64>,
    /// The named face regions: the sidecar's when it has any, otherwise the embedded XMP's.
    pub named_regions: Vec<NamedRegion>,
}

/// Applies design D4's precedence to `sources`.
#[must_use]
pub fn resolve(sources: &Sources<'_>) -> Resolved {
    let exif = sources.exif;
    let video = sources.video;
    Resolved {
        description: description(sources),
        taken: taken(sources),
        geo: geo(sources),
        width: exif
            .and_then(|meta| meta.width)
            .or(video.and_then(|meta| meta.width)),
        height: exif
            .and_then(|meta| meta.height)
            .or(video.and_then(|meta| meta.height)),
        orientation: exif.and_then(|meta| meta.orientation),
        duration_ms: video.and_then(|meta| meta.duration_ms),
        make: exif.and_then(|meta| meta.make.clone()),
        model: exif.and_then(|meta| meta.model.clone()),
        lens: exif.and_then(|meta| meta.lens.clone()),
        f_number: exif.and_then(|meta| meta.f_number),
        exposure_s: exif.and_then(|meta| meta.exposure_s),
        iso: exif.and_then(|meta| meta.iso),
        focal_mm: exif.and_then(|meta| meta.focal_mm),
        named_regions: named_regions(sources),
    }
}

/// The named face regions of the sidecar file, else of the embedded XMP.
fn named_regions(sources: &Sources<'_>) -> Vec<NamedRegion> {
    let named = |xmp: &Xmp| -> Vec<NamedRegion> {
        xmp.regions
            .iter()
            .filter_map(|region| {
                let name = region.name.as_deref().filter(|name| !name.is_empty())?;
                let area = region.area;
                let unit = 0.0..=1.0;
                let valid = unit.contains(&area.x)
                    && unit.contains(&area.y)
                    && area.width > 0.0
                    && unit.contains(&area.width)
                    && area.height > 0.0
                    && unit.contains(&area.height);
                valid.then(|| NamedRegion {
                    name: name.to_owned(),
                    area: region.area,
                })
            })
            .collect()
    };
    let sidecar = sources.sidecar.map(named).unwrap_or_default();
    if sidecar.is_empty() {
        sources.embedded.map(named).unwrap_or_default()
    } else {
        sidecar
    }
}

/// The description: override, sidecar, embedded XMP, EXIF without camera junk, supplement.
fn description(sources: &Sources<'_>) -> Option<String> {
    let stated = sources
        .overrides
        .and_then(|overrides| overrides.description.clone())
        .or_else(|| sources.leading().and_then(|xmp| xmp.description.clone()))
        .or_else(|| sources.embedded.and_then(|xmp| xmp.description.clone()));
    stated
        .or_else(|| {
            sources
                .exif
                .and_then(|meta| meta.description.clone())
                .filter(|description| !camera_junk(description))
        })
        .or_else(|| sources.supplement().and_then(|xmp| xmp.description.clone()))
}

/// Whether `description` is one of the placeholders cameras write.
fn camera_junk(description: &str) -> bool {
    let description = description.trim().to_ascii_uppercase();
    CAMERA_JUNK.contains(&description.as_str())
}

/// The capture time, in design D4's order; the file time is the last resort.
fn taken(sources: &Sources<'_>) -> Taken {
    if let Some(local) = sources
        .overrides
        .and_then(|overrides| overrides.taken_local)
    {
        let offset = sources
            .overrides
            .and_then(|overrides| overrides.tz_offset_min)
            .and_then(|minutes| UtcOffset::from_whole_seconds(i32::from(minutes) * 60).ok());
        return Taken::new(local, offset, TakenSource::Override);
    }
    if let Some(value) = sources.leading().and_then(Xmp::capture_time) {
        return Taken::new(value.local, value.offset, TakenSource::Sidecar);
    }
    if let Some(value) = sources
        .embedded
        .map(Xmp::capture_time)
        .and_then(|time| time)
    {
        return Taken::new(value.local, value.offset, TakenSource::EmbeddedXmp);
    }
    if let Some(mut taken) = sources.exif.and_then(time::from_exif) {
        if taken.offset.is_none()
            && let Some(stamp) = sources.exif.and_then(|meta| meta.gps_stamp)
        {
            taken = Taken::new(
                taken.local,
                time::offset_from_gps_time(stamp, taken.local),
                taken.source,
            );
        }
        return taken;
    }
    if let Some(taken) = sources.video.and_then(|meta| meta.taken) {
        return taken;
    }
    if let Some(value) = sources.supplement().and_then(Xmp::capture_time) {
        return Taken::new(value.local, value.offset, TakenSource::Sidecar);
    }
    time::from_file_name(sources.file_name).map_or_else(
        || time::from_file_time(sources.file_time),
        |local| Taken::new(local, None, TakenSource::FileName),
    )
}

/// The location: the override (or its clearing), then sidecar, embedded, EXIF, video,
/// supplement.
fn geo(sources: &Sources<'_>) -> Option<Geo> {
    if let Some(overrides) = sources.overrides {
        if overrides.location_cleared {
            return None;
        }
        if overrides.location.is_some() {
            return overrides.location;
        }
    }
    let xmp = |location: Option<&stube_xmp::Location>| {
        location.and_then(|location| {
            Geo::checked(location.latitude, location.longitude, location.altitude)
        })
    };
    xmp(sources
        .leading()
        .and_then(|metadata| metadata.location.as_ref()))
    .or_else(|| {
        xmp(sources
            .embedded
            .and_then(|metadata| metadata.location.as_ref()))
    })
    .or_else(|| sources.exif.and_then(|meta| meta.geo))
    .or_else(|| sources.video.and_then(|meta| meta.geo))
    .or_else(|| {
        xmp(sources
            .supplement()
            .and_then(|metadata| metadata.location.as_ref()))
    })
}

#[cfg(test)]
mod tests {
    use ::time::macros::datetime;
    use stube_xmp::Timestamp;

    use super::*;
    use crate::meta::TakenSource;

    fn sidecar() -> Xmp {
        let mut metadata = Xmp::default();
        metadata.description = Some("Sidecar caption".into());
        metadata.date_time_original = Some(Timestamp {
            local: datetime!(2014-05-05 14:00:00),
            offset: Some(UtcOffset::from_hms(1, 0, 0).unwrap()),
        });
        metadata.location = Some(stube_xmp::Location {
            latitude: 46.4417,
            longitude: 14.5033,
            altitude: Some(250.0),
        });
        metadata
    }

    fn embedded() -> Xmp {
        let mut metadata = Xmp::default();
        metadata.description = Some("Embedded caption".into());
        metadata.create_date = Some(Timestamp {
            local: datetime!(2019-01-01 08:00:00),
            offset: None,
        });
        metadata
    }

    fn sources<'a>(sidecar: &'a Xmp, embedded: &'a Xmp, exif: &'a ExifMeta) -> Sources<'a> {
        Sources {
            sidecar: Some(sidecar),
            embedded: Some(embedded),
            exif: Some(exif),
            file_name: "IMG_1.JPG",
            file_time: datetime!(2024-01-01 00:00:00 UTC),
            ..Sources::default()
        }
    }

    #[test]
    fn sidecar_beats_embedded() {
        let (sidecar, embedded) = (sidecar(), embedded());
        let exif = ExifMeta {
            description: Some("EXIF caption".into()),
            ..ExifMeta::default()
        };

        let resolved = resolve(&sources(&sidecar, &embedded, &exif));

        assert_eq!(resolved.description.as_deref(), Some("Sidecar caption"));
        assert_eq!(resolved.taken.local, datetime!(2014-05-05 14:00:00));
        assert_eq!(resolved.taken.source, TakenSource::Sidecar);
        assert_eq!(
            resolved.taken.offset.map(UtcOffset::whole_minutes),
            Some(60)
        );
        let geo = resolved.geo.unwrap();
        assert!((geo.latitude - 46.4417).abs() < 1e-9);
    }

    #[test]
    fn a_supplement_only_fills_gaps() {
        let (mut sidecar, embedded) = (sidecar(), embedded());
        sidecar.supplement = true;
        let exif = ExifMeta {
            geo: Geo::checked(1.0, 2.0, None),
            ..ExifMeta::default()
        };

        let resolved = resolve(&sources(&sidecar, &embedded, &exif));
        assert_eq!(resolved.description.as_deref(), Some("Embedded caption"));
        assert_eq!(resolved.taken.source, TakenSource::EmbeddedXmp);
        assert_eq!(resolved.geo.map(|geo| geo.latitude), Some(1.0));

        let exif = ExifMeta {
            description: Some("DIGITAL CAMERA".into()),
            ..ExifMeta::default()
        };
        let resolved = resolve(&sources(&sidecar, &Xmp::default(), &exif));
        assert_eq!(resolved.description.as_deref(), Some("Sidecar caption"));
        assert_eq!(resolved.taken.local, datetime!(2014-05-05 14:00:00));
        assert_eq!(resolved.taken.source, TakenSource::Sidecar);
        assert_eq!(resolved.geo.map(|geo| geo.latitude), Some(46.4417));
    }

    #[test]
    fn a_supplement_dates_a_photo_before_its_name_does() {
        let mut sidecar = sidecar();
        sidecar.supplement = true;
        let resolved = resolve(&Sources {
            sidecar: Some(&sidecar),
            file_name: "IMG_20260704_101500.jpg",
            ..Sources::default()
        });
        assert_eq!(resolved.taken.local, datetime!(2014-05-05 14:00:00));
    }

    #[test]
    fn an_override_beats_a_supplement() {
        let mut sidecar = sidecar();
        sidecar.supplement = true;
        let overrides = Overrides {
            description: Some("Mine".into()),
            location_cleared: true,
            ..Overrides::default()
        };
        let resolved = resolve(&Sources {
            overrides: Some(&overrides),
            sidecar: Some(&sidecar),
            ..Sources::default()
        });
        assert_eq!(resolved.description.as_deref(), Some("Mine"));
        assert_eq!(resolved.geo, None);
    }

    #[test]
    fn override_beats_all() {
        let (sidecar, embedded) = (sidecar(), embedded());
        let exif = ExifMeta::default();
        let overrides = Overrides {
            description: Some("Mine".into()),
            taken_local: Some(datetime!(2020-01-02 03:04:05)),
            tz_offset_min: Some(-300),
            location: Some(Geo {
                latitude: 10.0,
                longitude: 20.0,
                altitude: None,
            }),
            location_cleared: false,
        };
        let mut sources = sources(&sidecar, &embedded, &exif);
        sources.overrides = Some(&overrides);

        let resolved = resolve(&sources);

        assert_eq!(resolved.description.as_deref(), Some("Mine"));
        assert_eq!(resolved.taken.local, datetime!(2020-01-02 03:04:05));
        assert_eq!(
            resolved.taken.offset.map(UtcOffset::whole_minutes),
            Some(-300)
        );
        assert_eq!(resolved.taken.source, TakenSource::Override);
        assert_eq!(resolved.taken.instant(), datetime!(2020-01-02 08:04:05 UTC));
        let geo = resolved.geo.unwrap();
        assert_eq!((geo.latitude, geo.longitude), (10.0, 20.0));
    }

    #[test]
    fn camera_junk_description_ignored() {
        let exif = ExifMeta {
            description: Some("OLYMPUS DIGITAL CAMERA".into()),
            ..ExifMeta::default()
        };

        let resolved = resolve(&Sources {
            exif: Some(&exif),
            embedded: Some(&Xmp::default()),
            sidecar: Some(&Xmp::default()),
            file_name: "P1010001.JPG",
            file_time: datetime!(2024-01-01 00:00:00 UTC),
            ..Sources::default()
        });

        assert_eq!(resolved.description, None);
        assert_eq!(resolved.taken.source, TakenSource::FileTime);
    }

    #[test]
    fn gps_time_fills_an_exif_offset() {
        let exif = ExifMeta {
            taken: Some(Taken::new(
                datetime!(2026-07-04 10:15:00),
                None,
                TakenSource::Exif,
            )),
            gps_stamp: Some(datetime!(2026-07-04 08:15:00)),
            ..ExifMeta::default()
        };

        let resolved = resolve(&Sources {
            exif: Some(&exif),
            embedded: Some(&Xmp::default()),
            sidecar: Some(&Xmp::default()),
            file_name: "IMG_1.JPG",
            file_time: datetime!(2024-01-01 00:00:00 UTC),
            ..Sources::default()
        });

        assert_eq!(
            resolved.taken.offset.map(UtcOffset::whole_minutes),
            Some(120)
        );
        assert!(resolved.taken.tz_known());
        assert_eq!(resolved.taken.instant(), datetime!(2026-07-04 08:15:00 UTC));
    }

    #[test]
    fn file_name_then_file_time() {
        let resolved = resolve(&Sources {
            file_name: "PXL_20260704_101500123.jpg",
            file_time: datetime!(2026-07-05 00:00:00 UTC),
            ..Sources::default()
        });
        assert_eq!(resolved.taken.local, datetime!(2026-07-04 10:15:00.123));
        assert_eq!(resolved.taken.source, TakenSource::FileName);

        let resolved = resolve(&Sources {
            file_name: "no-date.jpg",
            file_time: datetime!(2026-07-05 00:00:00 UTC),
            ..Sources::default()
        });
        assert_eq!(resolved.taken.local, datetime!(2026-07-05 00:00:00));
        assert_eq!(resolved.taken.source, TakenSource::FileTime);
        assert!(!resolved.taken.tz_known());
    }

    fn packet(regions: &[(&str, Option<&str>)]) -> Xmp {
        let items = regions
            .iter()
            .map(|(kind, name)| {
                let name = name.map_or_else(String::new, |name| {
                    format!("<mwg-rs:Name>{name}</mwg-rs:Name>")
                });
                format!(
                    r#"<rdf:li rdf:parseType="Resource"><mwg-rs:Type>{kind}</mwg-rs:Type>{name}<mwg-rs:Area stArea:x="0.1" stArea:y="0.4" stArea:w="0.1" stArea:h="0.12" stArea:unit="normalized"/></rdf:li>"#
                )
            })
            .collect::<Vec<_>>()
            .concat();
        let xml = format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/" xmlns:stArea="http://ns.adobe.com/xmp/sType/Area#" xmlns:stDim="http://ns.adobe.com/xmp/sType/Dimensions#"><mwg-rs:Regions rdf:parseType="Resource"><mwg-rs:AppliedToDimensions stDim:w="100" stDim:h="100" stDim:unit="pixel"/><mwg-rs:RegionList><rdf:Bag>{items}</rdf:Bag></mwg-rs:RegionList></mwg-rs:Regions></rdf:Description></rdf:RDF></x:xmpmeta>"#
        );
        stube_xmp::parse(xml.as_bytes()).unwrap()
    }

    fn region_names(resolved: &Resolved) -> Vec<&str> {
        resolved
            .named_regions
            .iter()
            .map(|region| region.name.as_str())
            .collect()
    }

    #[test]
    fn sidecar_named_faces_win_over_embedded() {
        let sidecar = packet(&[("Face", Some("Alice"))]);
        let embedded = packet(&[("Face", Some("Bob"))]);
        let resolved = resolve(&Sources {
            sidecar: Some(&sidecar),
            embedded: Some(&embedded),
            ..Sources::default()
        });
        assert_eq!(region_names(&resolved), ["Alice"]);
        assert_eq!(resolved.named_regions[0].area.x, 0.1);
    }

    #[test]
    fn embedded_named_faces_used_without_sidecar_faces() {
        let embedded = packet(&[("Face", Some("Bob"))]);
        let unnamed_sidecar = packet(&[("Face", None)]);
        for sidecar in [None, Some(&unnamed_sidecar), Some(&Xmp::default())] {
            let resolved = resolve(&Sources {
                sidecar,
                embedded: Some(&embedded),
                ..Sources::default()
            });
            assert_eq!(region_names(&resolved), ["Bob"]);
        }
    }

    #[test]
    fn unnamed_and_non_face_regions_are_dropped() {
        let sidecar = packet(&[("Face", None), ("Pet", Some("Rex")), ("Face", Some(""))]);
        let embedded = packet(&[("Face", Some("Bob")), ("Face", None), ("Pet", Some("Tom"))]);
        let resolved = resolve(&Sources {
            sidecar: Some(&sidecar),
            embedded: Some(&embedded),
            ..Sources::default()
        });
        assert_eq!(region_names(&resolved), ["Bob"]);
        let none = resolve(&Sources {
            sidecar: Some(&sidecar),
            ..Sources::default()
        });
        assert_eq!(region_names(&none), Vec::<&str>::new());
    }

    fn face_at(x: &str, y: &str, w: &str, h: &str) -> Xmp {
        let xml = format!(
            r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/" xmlns:stArea="http://ns.adobe.com/xmp/sType/Area#"><mwg-rs:Regions rdf:parseType="Resource"><mwg-rs:RegionList><rdf:Bag><rdf:li rdf:parseType="Resource"><mwg-rs:Type>Face</mwg-rs:Type><mwg-rs:Name>Alice</mwg-rs:Name><mwg-rs:Area stArea:x="{x}" stArea:y="{y}" stArea:w="{w}" stArea:h="{h}" stArea:unit="normalized"/></rdf:li></rdf:Bag></mwg-rs:RegionList></mwg-rs:Regions></rdf:Description></rdf:RDF></x:xmpmeta>"#
        );
        stube_xmp::parse(xml.as_bytes()).unwrap()
    }

    fn names_from(sidecar: &Xmp) -> Vec<String> {
        resolve(&Sources {
            sidecar: Some(sidecar),
            ..Sources::default()
        })
        .named_regions
        .into_iter()
        .map(|region| region.name)
        .collect()
    }

    #[test]
    fn invalid_region_areas_are_dropped() {
        for (x, y, w, h) in [
            ("NaN", "0.5", "0.1", "0.1"),
            ("0.5", "inf", "0.1", "0.1"),
            ("-0.1", "0.5", "0.1", "0.1"),
            ("0.5", "1.5", "0.1", "0.1"),
            ("0.5", "0.5", "0", "0.1"),
            ("0.5", "0.5", "0.1", "0"),
            ("0.5", "0.5", "1.5", "0.1"),
            ("0.5", "0.5", "0.1", "-inf"),
        ] {
            let sidecar = face_at(x, y, w, h);
            assert_eq!(sidecar.regions.len(), 1, "{x} {y} {w} {h}");
            assert!(names_from(&sidecar).is_empty(), "{x} {y} {w} {h}");
        }
    }

    #[test]
    fn region_boundaries_are_valid() {
        assert_eq!(names_from(&face_at("0", "1", "1", "1")), ["Alice"]);
    }

    #[test]
    fn invalid_only_sidecar_falls_back_to_valid_embedded() {
        let sidecar = face_at("NaN", "0.5", "0.1", "0.1");
        let embedded = packet(&[("Face", Some("Bob"))]);
        let resolved = resolve(&Sources {
            sidecar: Some(&sidecar),
            embedded: Some(&embedded),
            ..Sources::default()
        });
        assert_eq!(region_names(&resolved), ["Bob"]);
    }
}
