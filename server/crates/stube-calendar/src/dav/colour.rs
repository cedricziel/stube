//! `PROPPATCH`: a phone may give a calendar another colour, and change nothing else.
use super::{Folder, IntoResponse, Response, Status, colour_name};
use crate::{Store, calendars::CalendarColour};
use stube_dav::{Multistatus, PropPatchOp, PropStat, Property, Response as Entry};

/// The colour in `#RRGGBB` or `#RRGGBBAA`. The opacity does not count.
fn read(value: &str) -> Option<u32> {
    let digits = value.strip_prefix('#')?;
    let valid = matches!(digits.len(), 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit());
    u32::from_str_radix(digits.get(..6).filter(|_| valid)?, 16).ok()
}

/// How green or red, and how blue or yellow a colour is, in `OKLab`. Its lightness is left
/// out: all colours of Stube are dark, so a light grey would be nearest to orange.
fn hue(colour: u32) -> [f64; 2] {
    let [_, red, green, blue] = colour.to_be_bytes();
    let [red, green, blue] = [red, green, blue].map(|part| {
        let part = f64::from(part) / 255.0;
        if part <= 0.040_45 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    let long = 0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue;
    let medium = 0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue;
    let short = 0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue;
    let [long, medium, short] = [long, medium, short].map(f64::cbrt);
    [
        1.977_998_495_1 * long - 2.428_592_205_0 * medium + 0.450_593_709_9 * short,
        0.025_904_037_1 * long + 0.782_771_766_2 * medium - 0.808_675_766_0 * short,
    ]
}

fn nearest(value: &str) -> Option<CalendarColour> {
    let wanted = hue(read(value)?);
    let far = |colour: &CalendarColour| {
        let [a, b] = hue(colour.edge());
        (a - wanted[0]).hypot(b - wanted[1])
    };
    let all = CalendarColour::ALL.into_iter();
    all.min_by(|one, other| far(one).total_cmp(&far(other)))
}

/// Changes everything that is asked for, or nothing. Who can only see the calendar chooses its
/// colour in Stube, because phones take a colour that they may set for more than that.
pub(super) async fn recolour(
    store: &mut Store,
    folder: &Folder,
    body: &[u8],
) -> Result<Response, Status> {
    let patch = stube_dav::parse_proppatch(body).map_err(|_| Status::BAD_REQUEST)?;
    let (mut done, mut unreadable, mut fixed) = (Vec::new(), Vec::new(), Vec::new());
    let mut choice = None;
    for op in patch.ops {
        let (name, value) = match op {
            PropPatchOp::Set { name, value } => (name, Some(value.0)),
            PropPatchOp::Remove { name } => (name, None),
        };
        let list = if name != colour_name() || !folder.place.edits() {
            &mut fixed
        } else if let Some(value) = value {
            let colour = nearest(&value);
            choice = colour;
            if colour.is_some() {
                &mut done
            } else {
                &mut unreadable
            }
        } else {
            choice = None;
            &mut done
        };
        list.push(Property::empty(name));
    }
    let mut stats = Vec::new();
    if fixed.is_empty() && unreadable.is_empty() {
        if done.is_empty() {
            return Err(Status::BAD_REQUEST);
        }
        store
            .choose(folder.place, None, Some(choice))
            .await
            .map_err(|e| e.status())?;
        stats.push(PropStat::ok(done));
    } else {
        for (status, props) in [
            (Status::CONFLICT, unreadable),
            (Status::FAILED_DEPENDENCY, done),
        ] {
            if !props.is_empty() {
                stats.push(PropStat::failed(status, props));
            }
        }
        if !fixed.is_empty() {
            let why = "cannot-modify-protected-property";
            stats.push(PropStat::failed(Status::FORBIDDEN, fixed).because(why));
        }
    }
    let mut result = Multistatus::new();
    result.push(Entry::props(&folder.path, stats));
    Ok(result.answer().into_response())
}

#[cfg(test)]
mod tests {
    use super::nearest;
    use crate::calendars::CalendarColour::{
        self, Blue, Green, Grey, Orange, Pink, Purple, Red, Teal,
    };

    #[test]
    fn any_colour_becomes_the_nearest_of_the_eight() {
        for colour in CalendarColour::ALL {
            let edge = format!("#{:06X}FF", colour.edge());
            assert_eq!(nearest(&edge), Some(colour), "{edge}");
        }
        for (value, colour) in [
            ("#ff0000", Red),
            ("#FF950080", Orange),
            ("#FFCC00FF", Orange),
            ("#34C759FF", Green),
            ("#00FFFFFF", Teal),
            ("#007AFFFF", Blue),
            ("#AF52DEFF", Purple),
            ("#D6409FFF", Pink),
            ("#8E8E93FF", Grey),
            ("#FFFFFFFF", Grey),
            ("#00000000", Grey),
        ] {
            assert_eq!(nearest(value), Some(colour), "{value}");
        }
        for value in [
            "", "red", "FF0000", "#F00", "#FF00000", "#GG0000", "#+F0000", "#é0000",
        ] {
            assert_eq!(nearest(value), None, "{value}");
        }
    }
}
