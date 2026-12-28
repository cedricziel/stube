//! What a person changes in a contact. A field that is left out keeps its bytes.
use serde::{Deserialize, Deserializer};
use utoipa::ToSchema;

/// Tells `null`, which clears a field, from a field that is not there.
fn given<'de, D: Deserializer<'de>>(from: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(from).map(|text| Some(text.unwrap_or_default()))
}

/// A phone number or an email address in a change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ContactEntryChange {
    /// The entry of this revision that stays. Without it, the entry is new.
    #[schema(nullable = false)]
    pub id: Option<u32>,
    /// The number or address. Left out, it stays as it is.
    #[schema(nullable = false)]
    pub value: Option<String>,
    /// `mobile`, `home`, `work`, `main`, `home fax`, `work fax`, `fax`, `pager`, `other` or
    /// own words. Left out, it stays as it is. Empty or null removes it.
    #[serde(default, deserialize_with = "given")]
    pub label: Option<String>,
}

/// A postal address in a change. A part that is left out stays as it is, and an empty one
/// is cleared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ContactAddressChange {
    /// The address of this revision that stays. Without it, the address is new.
    #[schema(nullable = false)]
    pub id: Option<u32>,
    /// `home`, `work`, `other` or own words. Left out, it stays as it is. Empty or null
    /// removes it.
    #[serde(default, deserialize_with = "given")]
    pub label: Option<String>,
    /// The number of a post office box.
    #[schema(nullable = false)]
    pub po_box: Option<String>,
    /// The apartment, floor or building.
    #[schema(nullable = false)]
    pub extended: Option<String>,
    /// The street and number, in one or more lines.
    #[schema(nullable = false)]
    pub street: Option<String>,
    /// The town or city.
    #[schema(nullable = false)]
    pub city: Option<String>,
    /// The state, province or region.
    #[schema(nullable = false)]
    pub region: Option<String>,
    /// The postal code.
    #[schema(nullable = false)]
    pub postal_code: Option<String>,
    /// The country.
    #[schema(nullable = false)]
    pub country: Option<String>,
}

/// The fields to change. A field that is left out stays exactly as it is saved, and an empty
/// or null one is cleared. A list replaces the whole list: an entry with its `id` stays, one
/// without is added, and one that is not listed is removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ContactChange {
    /// The name that lists show. Empty or null takes it from the name parts, the company, an
    /// email address or a number. Left out, it follows the name parts if it was made of them.
    #[serde(default, deserialize_with = "given")]
    pub name: Option<String>,
    /// Such as `Dr.`.
    #[serde(default, deserialize_with = "given")]
    pub prefix: Option<String>,
    /// The given name.
    #[serde(default, deserialize_with = "given")]
    pub first_name: Option<String>,
    /// Further given names.
    #[serde(default, deserialize_with = "given")]
    pub middle_name: Option<String>,
    /// The family name.
    #[serde(default, deserialize_with = "given")]
    pub last_name: Option<String>,
    /// Such as `Jr.`.
    #[serde(default, deserialize_with = "given")]
    pub suffix: Option<String>,
    /// All phone numbers.
    #[schema(nullable = false)]
    pub phones: Option<Vec<ContactEntryChange>>,
    /// All email addresses.
    #[schema(nullable = false)]
    pub emails: Option<Vec<ContactEntryChange>>,
    /// All postal addresses.
    #[schema(nullable = false)]
    pub addresses: Option<Vec<ContactAddressChange>>,
    /// `1985-04-12`, or `--04-12` without a year.
    #[serde(default, deserialize_with = "given")]
    pub birthday: Option<String>,
    /// The company or organization.
    #[serde(default, deserialize_with = "given")]
    pub company: Option<String>,
    /// The job title.
    #[serde(default, deserialize_with = "given")]
    pub job_title: Option<String>,
    /// Notes, in one or more lines.
    #[serde(default, deserialize_with = "given")]
    pub notes: Option<String>,
    /// A picture as base64: JPEG, PNG, GIF or WebP, at most 512 KiB. Empty or null removes the
    /// one that is there. Left out, it stays as it is.
    #[serde(default, deserialize_with = "given")]
    pub photo: Option<String>,
}

/// A field that cannot be saved as it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The field as a JSON pointer into the change.
    pub pointer: String,
    /// What a person can do about it.
    pub detail: &'static str,
}

/// Why a change was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Some fields cannot be saved.
    Fields(Vec<Fault>),
    /// The photo is above [`crate::MAX_PHOTO_BYTES`], or the card would be larger than
    /// [`crate::MAX_CARD_BYTES`].
    TooLarge,
}
