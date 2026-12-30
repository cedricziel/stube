//! Guesses who sent a letter, when, and how much it is for (household-paperwork D6), from the
//! text that search already has. Fixed rules, and a person confirms: in doubt there is no
//! guess, because a wrong value costs more than a missing one.
//!
//! The text comes from strangers. Every rule passes over a bounded part of it a fixed number
//! of times, and nothing here is logged.

use stube_sdk::time::{Date, Month};

use super::{MAX_AMOUNT, MAX_SUPPLIER, Paperwork, date, digits};

/// How much is read at each end of a text, in bytes: about two full pages. A letter names its
/// sender and date on the first page and its total there or on the last one.
const PART: usize = 8 * 1024;

/// Stands for what was left out between the two ends.
const GAP: &str = "…";

/// The lines of the letterhead, where the sender and an unnamed date are looked for.
const SENDER_LINES: usize = 8;
const DATE_LINES: usize = 25;

/// A longer line is running text, and no sender.
const MAX_SENDER_LINE: usize = 200;

/// Guesses from `text`. `known` are senders that the caller can see on other files; a day
/// after `today` is no date of a letter.
pub(super) fn suggest(text: &str, known: &[String], today: Date) -> Paperwork {
    let lines = lines(text);
    let first: Vec<_> = filled(first_part(text)).collect();
    let (amount_minor, currency) = amount(&lines).unzip();
    Paperwork {
        supplier: supplier(&first, known),
        document_date: day(&first, today),
        amount_minor,
        currency: currency.map(str::to_owned),
    }
}

/// The lines that hold something, of both ends of `text`.
fn lines(text: &str) -> Vec<&str> {
    if text.len() <= 2 * PART {
        return filled(text).collect();
    }
    let tail = cut(text, text.len() - PART).1;
    let tail = tail.find('\n').map_or("", |start| &tail[start..]);
    filled(first_part(text))
        .chain([GAP])
        .chain(filled(tail))
        .collect()
}

fn filled(part: &str) -> impl Iterator<Item = &str> {
    part.lines().map(str::trim).filter(|line| !line.is_empty())
}

/// The start of `text`. A line that the cut goes through is left out, here and in [`lines`], so
/// half a number or a total without its label is never read.
fn first_part(text: &str) -> &str {
    if text.len() <= PART {
        return text;
    }
    let head = cut(text, PART).0;
    head.rfind('\n').map_or("", |end| &head[..end])
}

fn cut(text: &str, mut at: usize) -> (&str, &str) {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    text.split_at(at)
}

/// Where a word that begins with `start` begins in `line`, both in lower case.
fn word_at(line: &str, start: &str) -> Option<usize> {
    line.match_indices(start)
        .map(|(at, _)| at)
        .find(|at| !line[..*at].ends_with(char::is_alphabetic))
}

fn has_any(line: &str, starts: &[&str]) -> bool {
    starts.iter().any(|start| word_at(line, start).is_some())
}

/// What stands after the first of `labels` in `line`, as whole words.
fn after<'a>(line: &'a str, labels: &[&str]) -> Option<&'a str> {
    // Keeps every offset, which full lower case does not. The labels are ASCII.
    let lower = line.to_ascii_lowercase();
    labels
        .iter()
        .flat_map(|label| {
            lower
                .match_indices(label)
                .map(|(at, label)| (at, at + label.len()))
        })
        .filter(|(start, end)| {
            !line[..*start].ends_with(char::is_alphabetic)
                && !line[*end..].starts_with(char::is_alphabetic)
        })
        .min_by_key(|(start, end)| (*start, usize::MAX - end))
        .map(|(_, end)| &line[end..])
}

/// What a label says.
enum Said<T> {
    Nothing,
    Unsure,
    Value(T),
}

/// The one value that all lines with a label agree on. `on` reads what stands after the label
/// in its own line, `alone` a line that holds a value and nothing else, and `other` knows the
/// labels of other values.
fn agreed<T: Copy + PartialEq>(
    lines: &[&str],
    label: impl Fn(&str) -> Option<&str>,
    on: impl Fn(&str, &str) -> Said<T>,
    alone: impl Fn(&str) -> Said<T>,
    other: impl Fn(&str) -> bool,
) -> Said<T> {
    let mut found = None;
    for (at, line) in lines.iter().enumerate() {
        let Some(rest) = label(line) else { continue };
        let said = if rest.contains(char::is_alphanumeric) {
            on(line, rest)
        } else {
            // In columns that were read one after the other, the next value belongs to
            // another label. A lone number is the page.
            let column = lines
                .get(at + 2)
                .filter(|next| next.contains(|c: char| !c.is_ascii_digit()))
                .is_some_and(|next| !matches!(alone(next), Said::Nothing))
                || at.checked_sub(1).is_some_and(|before| {
                    let before = lines[before];
                    other(before) && !before.contains(|c: char| c.is_ascii_digit())
                });
            match lines.get(at + 1).map_or(Said::Nothing, |next| alone(next)) {
                Said::Value(_) if column => Said::Unsure,
                said => said,
            }
        };
        match said {
            Said::Nothing => {}
            Said::Unsure => return Said::Unsure,
            Said::Value(value) if found.is_some_and(|found| found != value) => {
                return Said::Unsure;
            }
            Said::Value(value) => found = Some(value),
        }
    }
    found.map_or(Said::Nothing, Said::Value)
}

// Amounts.

type Money = (i64, &'static str);

/// The labels of a total, the surest first: what is left to pay may differ from the bill.
const TOTALS: [&[&str]; 3] = [
    &[
        "zu zahlen",
        "zu zahlender betrag",
        "zahlbetrag",
        "zahlungsbetrag",
        "amount due",
        "balance due",
        "total due",
    ],
    &[
        "bruttobetrag",
        "endbetrag",
        "gesamtbetrag",
        "gesamtsumme",
        "rechnungsbetrag",
        "grand total",
        "invoice total",
        "total amount",
    ],
    &["gesamt", "summe", "total"],
];

/// A line with one of these is no total, or one of something else.
const NO_TOTAL: [&str; 25] = [
    "abschlag",
    "anzahlung",
    "bezahlt",
    "deposit",
    "discount",
    "ersparnis",
    "excl",
    "exkl",
    "last year",
    "monatlich",
    "net",
    "ohne",
    "paid",
    "per month",
    "previous",
    "rabatt",
    "saving",
    "skonto",
    "sub total",
    "sub-total",
    "subtotal",
    "vorjahr",
    "without",
    "zwischensumme",
    "zzgl",
];
const PART_PAID: [&str; 11] = [
    "abschlag",
    "angezahlt",
    "anzahlung",
    "bezahlt",
    "deposit",
    "gezahlt",
    "paid",
    "part payment",
    "prepayment",
    "teilzahlung",
    "vorauszahlung",
];
const TAX: [&str; 6] = [
    "mehrwertsteuer",
    "mwst",
    "tax",
    "umsatzsteuer",
    "ust",
    "vat",
];
const INCLUDED: [&str; 4] = ["enth", "incl", "inkl", "including"];

const CREDIT_NOTE: [&str; 4] = [
    "credit note",
    "gutschrift",
    "rechnungskorrektur",
    "stornorechnung",
];

fn no_total(lower: &str) -> bool {
    has_any(lower, &NO_TOTAL) || (has_any(lower, &TAX) && !has_any(lower, &INCLUDED))
}

fn amount(lines: &[&str]) -> Option<Money> {
    // A heading; in the list of a bill the same word has an amount beside it.
    let credit = lines.iter().take(DATE_LINES).any(|line| {
        let lower = line.to_lowercase();
        CREDIT_NOTE.iter().any(|name| lower.starts_with(name)) && amounts(line).is_empty()
    });
    // Money that comes back, beside a total that was paid already.
    let comes_back = |line: &&str| {
        word_at(&line.to_lowercase(), "guthaben").is_some() && !amounts(line).is_empty()
    };
    if !credit && lines.iter().any(comes_back) {
        return None;
    }
    for labels in TOTALS {
        let said = agreed(
            lines,
            |line| after(line, labels).filter(|_| !no_total(&line.to_lowercase())),
            total_in,
            |line| {
                if line.chars().filter(|c| c.is_alphabetic()).count() > 4 {
                    return Said::Nothing;
                }
                match amounts(line)[..] {
                    [Some(money)] => Said::Value(money),
                    [] if !names_money(line) && !only_number(line) => Said::Nothing,
                    _ => Said::Unsure,
                }
            },
            |line| no_total(&line.to_lowercase()),
        );
        match said {
            Said::Nothing => {}
            Said::Unsure => return None,
            Said::Value(money) if labels != TOTALS[0] && contested(lines, money) => return None,
            Said::Value((minor, code)) if credit => return Some((-minor.abs(), code)),
            Said::Value(money) => return Some(money),
        }
    }
    None
}

/// Whether another line speaks against `total`: a part that is paid already, or a total that is
/// larger or not sure.
/// A smaller one is often the sum before tax.
fn contested(lines: &[&str], total: Money) -> bool {
    lines.iter().any(|line| {
        let lower = line.to_lowercase();
        (has_any(&lower, &PART_PAID) && !amounts(line).is_empty())
            || after(line, TOTALS[2])
                .filter(|_| !no_total(&lower))
                .is_some_and(|rest| {
                    amounts(rest)
                        .into_iter()
                        .any(|money| money.is_none_or(|(minor, _)| minor.abs() > total.0.abs()))
                })
    })
}

/// The total in `rest`, what stands after its label in `line`.
fn total_in(line: &str, rest: &str) -> Said<Money> {
    let Some(mut found) = amounts(rest).into_iter().collect::<Option<Vec<_>>>() else {
        return Said::Unsure;
    };
    found.dedup();
    match found[..] {
        [] if names_money(rest) || starts_with_number(rest) => Said::Unsure,
        [] => Said::Nothing,
        [money] => Said::Value(money),
        // Net, tax and total in one line, or a total with the tax in it.
        _ => {
            let largest = found.iter().copied().max_by_key(|(minor, _)| minor.abs());
            let sum = found
                .iter()
                .try_fold(0_i64, |sum, (minor, _)| sum.checked_add(*minor));
            match largest {
                Some((minor, code))
                    if found
                        .iter()
                        .all(|(part, other)| *other == code && (*part < 0) == (minor < 0))
                        && (sum == minor.checked_mul(2)
                            || (has_any(&line.to_lowercase(), &INCLUDED)
                                && !TOTALS.iter().any(|labels| after(rest, labels).is_some()))) =>
                {
                    Said::Value((minor, code))
                }
                _ => Said::Unsure,
            }
        }
    }
}

/// Whether `text` names a currency or holds a number such as `0,00`, which `amounts` leaves out.
fn names_money(text: &str) -> bool {
    text.contains(['€', '£', '$'])
        || text
            .split(|c: char| !c.is_alphabetic())
            .any(|word| code(word).is_some())
        || words(text).any(|word| {
            word.contains(['.', ','])
                && (minor(word, 2).is_some() || word.trim_matches(['0', '.', ',']).is_empty())
        })
}

/// Whether `word` is a number and nothing else, such as `0` or `1,234`, and no date.
fn is_number(word: &str) -> bool {
    word.chars()
        .all(|c| c.is_ascii_digit() || SEPARATORS.contains(&c))
        && in_figures(word).is_none()
}

fn only_number(line: &str) -> bool {
    let mut words = words(line);
    words.next().is_some_and(is_number) && words.next().is_none()
}

/// Whether a number without a currency follows a label: a sum, unless it begins a date or counts
/// days.
fn starts_with_number(rest: &str) -> bool {
    let start: Vec<_> = words(rest).take(3).collect();
    start.first().is_some_and(|word| is_number(word))
        && in_words(&start).is_none()
        && !start
            .get(1)
            .is_some_and(|unit| has_any(&unit.to_lowercase(), &["tag", "day", "woche", "week"]))
}

/// Every amount in `line` that has its currency beside it, `None` for one that cannot be read
/// for sure. That one counts too: it makes the whole line doubtful.
fn amounts(line: &str) -> Vec<Option<Money>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = line[at..].find(|c: char| c.is_ascii_digit()) {
        let start = at + start;
        let end = line[start..]
            .find(|c: char| !c.is_ascii_digit() && !SEPARATORS.contains(&c))
            .map_or(line.len(), |len| start + len);
        let (before, behind) = (&line[..start], &line[end..]);
        match money(before, &line[start..end], behind) {
            None if !beside_currency(before, behind) => {}
            money => found.push(money),
        }
        at = end;
    }
    found
}

const SEPARATORS: [char; 4] = ['.', ',', '\'', '’'];
const MINUS: [char; 2] = ['-', '−'];

/// White space, and what a letter may have between the thousands besides [`SEPARATORS`].
fn is_gap(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}' | '´' | '`' | '‘')
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '−' | '–' | '—')
}

fn beside_currency(before: &str, behind: &str) -> bool {
    // "90,1O €": a misread digit between the number and its currency.
    let behind = behind
        .char_indices()
        .take(LONGEST_CURRENCY + 1)
        .find(|(_, c)| !c.is_alphanumeric())
        .filter(|(at, _)| code(&behind[..*at]).is_none())
        .map_or(behind, |(at, _)| &behind[at..]);
    let sign = |c: char| is_gap(c) || is_dash(c);
    !behind.trim_start().starts_with('%')
        && (currency_at_start(behind.trim_start_matches(sign)).is_some()
            || currency_at_end(before.trim_end_matches(sign)).is_some())
}

/// Whether `behind`, what stands after an amount, may turn it into a credit: "84,20 €-",
/// "84,20 € - 10,00 €" or "84.20 CR". A dash before words is only a dash.
fn may_be_credit(behind: &str) -> bool {
    let behind = behind.trim_start();
    if let Some(rest) = behind.strip_prefix(is_dash) {
        return !rest.trim_start().starts_with(char::is_alphabetic);
    }
    behind
        .strip_prefix("CR")
        .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
}

/// Whether `token` is only a part of a number: "1 234,56", ".50" or "84 ,20".
fn is_part(before: &str, token: &str, behind: &str) -> bool {
    const POINT: [char; 2] = ['.', ','];
    let digit = |c: char| c.is_ascii_digit();
    let whole = !token.trim_end_matches(POINT).contains(|c| !digit(c));
    // Many points lead the eye to a number in a table.
    if let Some(rest) = before.strip_suffix(POINT)
        && (whole || !rest.ends_with(POINT))
    {
        return true;
    }
    let next = behind.trim_start_matches(is_gap);
    let group = next.chars().take(4).take_while(|c| digit(*c)).count() == 3;
    whole
        && ((token.ends_with(POINT) && next.starts_with(digit))
            || (token.len() <= 3 && group)
            || next
                .strip_prefix(POINT)
                .is_some_and(|rest| rest.starts_with(digit))
            || before
                .trim_end()
                .strip_suffix(POINT)
                .is_some_and(|rest| rest.ends_with(digit)))
}

/// The number `token` between `before` and `behind`, with the currency on either side.
fn money(before: &str, token: &str, behind: &str) -> Option<Money> {
    let number = token.trim_end_matches(['.', ',']);
    // "84,-", and "2 100,00": two columns, or two thousand.
    if (number.len() < token.len() && behind.starts_with(['-', '–', '—']))
        || (number
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(number.len())
            == 3
            && before.ends_with(is_gap)
            && before
                .trim_end_matches(is_gap)
                .ends_with(|c: char| c.is_ascii_digit()))
    {
        return None;
    }
    if is_part(before, token, behind) {
        return None;
    }
    let (mut negative, mut before) = minus(before)?;
    let mut behind = behind;
    if let Some(rest) = behind.strip_prefix(MINUS)
        && !rest.starts_with(char::is_alphanumeric)
    {
        negative = true;
        behind = rest;
    }
    if behind.trim_start().starts_with('%') {
        return None;
    }
    let (right, behind) = match currency_at_start(behind) {
        Some((code, rest)) => (Some(code), rest),
        None => (None, behind),
    };
    if may_be_credit(behind) {
        return None;
    }
    let left = currency_at_end(before);
    let mut previous = false;
    if let Some((_, rest)) = left {
        // "84,20 EUR 95,00 USD": the first currency belongs to the number before it.
        previous = rest.trim_end().ends_with(|c: char| c.is_ascii_digit());
        let (more, rest) = minus(rest)?;
        negative |= more;
        before = rest;
    }
    // Brackets around an amount are a minus in some bills.
    if before.trim_end().ends_with('(') && behind.trim_start().starts_with(')') {
        return None;
    }
    // A letter that touches the number: a misread digit, or no number at all.
    if (left.is_none() && before.ends_with(char::is_alphabetic))
        || (right.is_none() && behind.starts_with(char::is_alphabetic))
    {
        return None;
    }
    let code = match (left.map(|(code, _)| code), right) {
        (Some(_), Some(right)) if previous => right,
        (Some(left), Some(right)) if left != right => return None,
        (left, right) => left.or(right)?,
    };
    let minor = minor(number, digits(code)?)?;
    Some((if negative { -minor } else { minor }, code))
}

/// Takes a minus from the end of `text`. `None` for a range or a dash, which are no sign.
fn minus(text: &str) -> Option<(bool, &str)> {
    if let Some(rest) = text.strip_suffix(MINUS) {
        return (!rest.ends_with(char::is_alphanumeric)).then_some((true, rest));
    }
    (!text.trim_end().ends_with(['-', '−', '–', '—'])).then_some((false, text))
}

/// The currencies that a letter to a household is likely to name. Other codes are also words,
/// such as `ALL` and `TRY`.
const CODES: [&str; 17] = [
    "AUD", "BGN", "CAD", "CHF", "CZK", "DKK", "EUR", "GBP", "HUF", "ISK", "JPY", "NOK", "NZD",
    "PLN", "RON", "SEK", "USD",
];

/// The letters in "euro". Every number in a line looks for a currency on both sides, so it must
/// not walk through a long word each time.
const LONGEST_CURRENCY: usize = 4;

/// The currency at the start of `text`, and what stands after it.
fn currency_at_start(text: &str) -> Option<(&'static str, &str)> {
    let text = text.trim_start();
    for (sign, code) in [('€', "EUR"), ('£', "GBP"), ('$', "USD")] {
        if let Some(rest) = text.strip_prefix(sign) {
            return Some((code, rest));
        }
    }
    let end = text
        .char_indices()
        .take(LONGEST_CURRENCY + 1)
        .find(|(_, c)| !c.is_alphanumeric())
        .map_or(text.len(), |(at, _)| at);
    code(&text[..end]).map(|code| (code, &text[end..]))
}

/// The currency at the end of `text`, and what stands before it.
fn currency_at_end(text: &str) -> Option<(&'static str, &str)> {
    let text = text.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ':' | ')'));
    if let Some(rest) = text.strip_suffix('$') {
        // Other countries have a dollar too.
        let rest = rest.strip_suffix("US").unwrap_or(rest);
        return (!rest.ends_with(char::is_alphabetic)).then_some(("USD", rest));
    }
    for (sign, code) in [('€', "EUR"), ('£', "GBP")] {
        if let Some(rest) = text.strip_suffix(sign) {
            return Some((code, rest));
        }
    }
    let start = text
        .char_indices()
        .rev()
        .take(LONGEST_CURRENCY + 1)
        .find(|(_, c)| !c.is_alphanumeric())
        .map_or(0, |(at, c)| at + c.len_utf8());
    code(&text[start..]).map(|code| (code, &text[..start]))
}

fn code(word: &str) -> Option<&'static str> {
    if word.eq_ignore_ascii_case("euro") {
        return Some("EUR");
    }
    CODES.into_iter().find(|code| *code == word)
}

/// `1.234,56`, `1,234.56` or `84` in the smallest unit. Zero is no amount to pay.
fn minor(number: &str, digits: u32) -> Option<i64> {
    let digits = usize::try_from(digits).ok()?;
    let (whole, sign, part) = match number.rfind(['.', ',']) {
        Some(at) if digits > 0 && number.len() - at - 1 == digits => (
            &number[..at],
            number[at..].chars().next(),
            &number[at + 1..],
        ),
        Some(_) if digits > 0 => return None,
        _ => (number, None, ""),
    };
    let whole = match whole.chars().find(|c| !c.is_ascii_digit()) {
        None => whole.to_owned(),
        found if found == sign => return None,
        Some(between) => {
            let mut groups = whole.split(between);
            let first = groups.next()?;
            let even =
                |group: &str| group.len() == 3 && group.bytes().all(|digit| digit.is_ascii_digit());
            if !(1..=3).contains(&first.len()) || !groups.all(even) {
                return None;
            }
            whole.split(between).collect()
        }
    };
    if whole.is_empty() || (whole.len() > 1 && whole.starts_with('0')) {
        return None;
    }
    format!("{whole}{part:0<digits$}")
        .parse()
        .ok()
        .filter(|minor| (1..=MAX_AMOUNT).contains(minor))
}

// Dates.

/// The labels of the day a bill was written.
const WRITTEN: [&str; 10] = [
    "ausstellungsdatum",
    "belegdatum",
    "bill date",
    "billing date",
    "date of invoice",
    "date of issue",
    "invoice date",
    "issue date",
    "rechnungsdatum",
    "statement date",
];

const DATED: [&str; 2] = ["datum", "date"];

/// A line with one of these holds another day.
const OTHER_DAY: [&str; 39] = [
    "abrechnung",
    "am",
    "appointment",
    "auftrag",
    "beginn",
    "behandl",
    "bestell",
    "birth",
    "bis",
    "by",
    "deliver",
    "due",
    "end",
    "expir",
    "faellig",
    "from",
    "fällig",
    "geb",
    "gültig",
    "ihr schreiben",
    "leistung",
    "liefer",
    "on",
    "order",
    "payable",
    "period",
    "seit",
    "service",
    "since",
    "start",
    "termin",
    "until",
    "valid",
    "vom",
    "von",
    "your",
    "zahlbar",
    "zeitraum",
    "zum",
];

const MONTHS: [(&[&str], Month); 12] = [
    (&["january", "januar", "jänner", "jan"], Month::January),
    (&["february", "februar", "feb"], Month::February),
    (&["march", "märz", "maerz", "mar", "mrz"], Month::March),
    (&["april", "apr"], Month::April),
    (&["may", "mai"], Month::May),
    (&["june", "juni", "jun"], Month::June),
    (&["july", "juli", "jul"], Month::July),
    (&["august", "aug"], Month::August),
    (&["september", "sept", "sep"], Month::September),
    (&["october", "oktober", "oct", "okt"], Month::October),
    (&["november", "nov"], Month::November),
    (&["december", "dezember", "dec", "dez"], Month::December),
];

fn other_day(lower: &str) -> bool {
    has_any(lower, &OTHER_DAY)
}

/// Finds what stands after a label in a line.
type Label = fn(&str) -> Option<&str>;

fn day(lines: &[&str], today: Date) -> Option<Date> {
    // Somewhere the next day has begun already.
    let latest = today.next_day().unwrap_or(today);
    let fits = |day: &Date| *day <= latest && day.year() >= 1950;
    let alone = |line: &str| only_day(line, 3).map_or(Said::Nothing, Said::from);
    let labels: [(Label, &[&str]); 2] = [(written, &WRITTEN), (dated, &DATED)];
    for (label, names) in labels {
        let on = |_: &str, rest: &str| labelled(rest, names);
        match agreed(lines, label, on, alone, |line| {
            other_day(&line.to_lowercase())
        }) {
            Said::Nothing => {}
            Said::Unsure => return None,
            Said::Value(day) => return Some(day).filter(fits),
        }
    }
    // "Musterstadt, den 3. September 2026" near the top.
    let mut top = lines
        .iter()
        .take(DATE_LINES)
        .filter(|line| !other_day(&line.to_lowercase()))
        .filter_map(|line| only_day(line, 6));
    let Written::Day(day) = top.next()? else {
        return None;
    };
    top.all(|other| matches!(other, Written::Day(other) if other == day))
        .then_some(day)
        .filter(fits)
}

/// The day in `rest`, what stands after one of `labels`. A label that comes again must have the
/// same day.
fn labelled(rest: &str, labels: &[&str]) -> Said<Date> {
    let mut rest = rest;
    let mut found = None;
    // No line of a letter has more, and a line that is full of labels must not be read once
    // for each of them.
    for _ in 0..3 {
        match (days(rest).first(), found) {
            (None, Some(day)) => return Said::Value(day),
            // Figures, but no day that is sure, such as 03/04/26.
            (None, None)
                if rest
                    .trim_start_matches([':', ' '])
                    .starts_with(|c: char| c.is_ascii_digit()) =>
            {
                return Said::Unsure;
            }
            (None, None) => return Said::Nothing,
            (Some(Written::Twice), _) => return Said::Unsure,
            (Some(Written::Day(day)), Some(before)) if *day != before => return Said::Unsure,
            (Some(Written::Day(day)), _) => found = Some(*day),
        }
        match after(rest, labels) {
            Some(next) => rest = next,
            None => return found.map_or(Said::Nothing, Said::Value),
        }
    }
    Said::Unsure
}

fn written(line: &str) -> Option<&str> {
    after(line, &WRITTEN)
}

/// "Datum" and "Date" at the start of a line; elsewhere they often belong to another word.
fn dated(line: &str) -> Option<&str> {
    let rest = after(line, &DATED)?;
    let starts = line.len() - rest.len() <= "datum".len();
    (starts && !other_day(&line.to_lowercase())).then_some(rest)
}

/// The words of `text` without the signs around them.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty())
}

#[derive(Clone, Copy, PartialEq)]
enum Written {
    Day(Date),
    /// It has two readings, such as 03/04/2026.
    Twice,
}

impl From<Written> for Said<Date> {
    fn from(day: Written) -> Self {
        match day {
            Written::Day(day) => Self::Value(day),
            Written::Twice => Self::Unsure,
        }
    }
}

/// The day in a line of at most `most` words. Different days are none that is sure.
fn only_day(line: &str, most: usize) -> Option<Written> {
    if words(line).count() > most {
        return None;
    }
    let days = days(line);
    let first = *days.first()?;
    Some(if days.iter().all(|day| *day == first) {
        first
    } else {
        Written::Twice
    })
}

fn days(text: &str) -> Vec<Written> {
    let words: Vec<_> = words(text).collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < words.len() {
        if let Some(day) = in_figures(words[at]) {
            found.push(day);
            at += 1;
        } else if let Some(day) = in_words(&words[at..]) {
            found.push(Written::Day(day));
            at += 3;
        } else {
            at += 1;
        }
    }
    found
}

/// `2026-11-03`, `03.11.2026`, `3.11.26` or `11/23/2026`.
fn in_figures(word: &str) -> Option<Written> {
    if let Some(day) = date(word) {
        return Some(Written::Day(day));
    }
    let sign = if word.contains('/') { '/' } else { '.' };
    let mut parts = word.split(sign);
    let (first, second, year) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (first, second) = (number(first, 1..=2)?, number(second, 1..=2)?);
    if sign == '/' {
        let year = number(year, 4..=4)?;
        let readings = (calendar(year, second, first), calendar(year, first, second));
        return match readings {
            (Some(one), Some(two)) if one != two => Some(Written::Twice),
            (one, two) => one.or(two).map(Written::Day),
        };
    }
    let year = match year.len() {
        2 => 2000 + number(year, 2..=2)?,
        _ => number(year, 4..=4)?,
    };
    calendar(year, second, first).map(Written::Day)
}

/// `3. November 2026`, `3rd November 2026` or `November 3, 2026`.
fn in_words(words: &[&str]) -> Option<Date> {
    let [first, second, year, ..] = words else {
        return None;
    };
    let year = number(year, 4..=4)?;
    let (month, day) = match month(first) {
        Some(month) => (month, *second),
        None => (month(second)?, *first),
    };
    let day = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| day.strip_suffix(end))
        .unwrap_or(day);
    Date::from_calendar_date(
        i32::from(year),
        month,
        u8::try_from(number(day, 1..=2)?).ok()?,
    )
    .ok()
}

fn month(word: &str) -> Option<Month> {
    let word = word.to_lowercase();
    MONTHS
        .into_iter()
        .find(|(names, _)| names.contains(&word.as_str()))
        .map(|(_, month)| month)
}

fn number(text: &str, length: std::ops::RangeInclusive<usize>) -> Option<u16> {
    (length.contains(&text.len()) && text.bytes().all(|digit| digit.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn calendar(year: u16, month: u16, day: u16) -> Option<Date> {
    let month = Month::try_from(u8::try_from(month).ok()?).ok()?;
    Date::from_calendar_date(i32::from(year), month, u8::try_from(day).ok()?).ok()
}

// Senders.

/// The last part of a word that names an organisation, also in German compounds.
const ORGANISATION: [&str; 34] = [
    "academy",
    "apotheke",
    "association",
    "bank",
    "clinic",
    "college",
    "company",
    "council",
    "gemeinde",
    "gesellschaft",
    "gmbh",
    "gymnasium",
    "hospital",
    "insurance",
    "kasse",
    "kindergarten",
    "kita",
    "klinik",
    "krankenhaus",
    "praxis",
    "practice",
    "school",
    "schule",
    "stadtwerke",
    "stiftung",
    "surgery",
    "universität",
    "university",
    "verband",
    "verein",
    "verlag",
    "versicherung",
    "wasserwerk",
    "werkstatt",
];

/// The same as a word of its own.
const FORMS: [&str; 15] = [
    "ag",
    "co",
    "e.v",
    "eg",
    "finanzamt",
    "inc",
    "kg",
    "kgaa",
    "llc",
    "llp",
    "ltd",
    "ohg",
    "plc",
    "se",
    "ug",
];

/// First words of a line that is an address, a heading or a sentence.
const NO_SENDER: [&str; 24] = [
    "an", "bei", "dear", "der", "die", "familie", "frau", "für", "herr", "herrn", "ihr", "ihre",
    "liebe", "miss", "mr", "mrs", "ms", "rechnung", "sehr", "to", "unser", "unsere", "wir", "your",
];

/// A sender that the caller knows and that stands in the letterhead, else the first line there
/// that names an organisation.
fn supplier(lines: &[&str], known: &[String]) -> Option<String> {
    let top = || {
        lines
            .iter()
            .take(SENDER_LINES)
            .filter(|line| line.len() <= MAX_SENDER_LINE)
    };
    let known: Vec<_> = known
        .iter()
        .filter(|name| name.chars().count() >= 3)
        .map(|name| (name, name.to_lowercase()))
        .collect();
    top()
        .find_map(|line| {
            let line = line.to_lowercase();
            // "Sehr geehrte ..." names who gets the letter.
            let other = words(&line)
                .next()
                .is_some_and(|word| NO_SENDER.contains(&word));
            known
                .iter()
                .filter(|(_, name)| {
                    line.match_indices(name.as_str()).any(|(at, name)| {
                        (at == 0 || !other)
                            && !line[..at].ends_with(char::is_alphanumeric)
                            && !line[at + name.len()..].starts_with(char::is_alphanumeric)
                    })
                })
                .max_by_key(|(_, name)| name.len())
                .map(|(name, _)| (*name).clone())
        })
        .or_else(|| top().find_map(|line| organisation(line)))
}

/// The organisation at the start of `line`, without the address beside it.
fn organisation(line: &str) -> Option<String> {
    let name = line
        .split(['·', '•', '|', ',', ';'])
        .next()?
        .split(" - ")
        .next()?
        .trim();
    let words: Vec<_> = words(name).map(str::to_lowercase).collect();
    let last = words.last()?;
    let form = |word: &String| FORMS.contains(&word.as_str());
    let named = words
        .iter()
        .any(|word| form(word) || ORGANISATION.iter().any(|end| word.ends_with(end)));
    let sentence = name.ends_with(['.', '!', '?']) && !form(last);
    (named
        && !sentence
        && words.len() <= 7
        && name.chars().count() <= MAX_SUPPLIER
        && !NO_SENDER.contains(&words[0].as_str())
        && !name.contains(|c: char| c.is_control() || c.is_ascii_digit() || matches!(c, ':' | '@')))
    .then(|| name.to_owned())
}

#[cfg(test)]
#[path = "suggest_tests.rs"]
mod tests;
