//! Ten synthetic letters, written before the rules. The people and companies are made up.

use std::hint::black_box;
use std::time::Instant;

use stube_sdk::time::{Date, Month};

use super::super::Paperwork;
use super::suggest;

const TODAY: (i32, Month, u8) = (2026, Month::December, 29);

/// What a person would write down: sender, date and the amount in cents.
type Values<'a> = (Option<&'a str>, Option<&'a str>, Option<(i64, &'a str)>);

/// Names that this person wrote for other files.
const KNOWN: [&str; 3] = ["Malermeister Horst Beispiel", "Stadtwerke Süd", "Bank"];

const LETTERS: [(&str, &str, Values<'static>); 10] = [
    (
        "a bill with net, tax and total",
        "Stadtwerke Süd GmbH\nHafenstraße 1, 12345 Musterstadt\nFamilie Muster\nGartenweg 5\n\
         12345 Musterstadt\nRechnung Nr. 2026-1187\nRechnungsdatum: 03.11.2026\n\
         Abrechnungszeitraum 01.10.2026 bis 31.10.2026\nVerbrauch 212 kWh\n\
         Nettobetrag 70,76 €\nMwSt. 19 % 13,44 €\nGesamtbetrag 84,20 €\n\
         Bitte überweisen Sie den Betrag bis 17.11.2026.\n",
        (
            Some("Stadtwerke Süd"),
            Some("2026-11-03"),
            Some((8420, "EUR")),
        ),
    ),
    (
        "a credit note",
        "Wasserwerk Nord AG\nPostfach 10 20, 54321 Beispielhausen\nErika Muster\nGutschrift\n\
         Datum 14.02.2026\nKundennummer 5512\nZu Ihrer Rechnung vom 20.01.2026\n\
         Zu viel berechnetes Wasser\nGesamtbetrag 12,50 EUR\n\
         Der Betrag wird mit der nächsten Rechnung verrechnet.\n",
        (
            Some("Wasserwerk Nord AG"),
            Some("2026-02-14"),
            Some((-1250, "EUR")),
        ),
    ),
    (
        "a bill with several dates",
        "Zahnarztpraxis Dr. Beispiel\nMarktplatz 3 · 12345 Musterstadt\nErika Muster\n\
         geboren am 04.05.1980\nBehandlung vom 12.06.2026\nRechnungsdatum 30.06.2026\n\
         Zahlbar bis 30.07.2026\nHonorar 121,00 EUR\nMaterial 25,00 EUR\n\
         Rechnungsbetrag 146,00 EUR\n",
        (
            Some("Zahnarztpraxis Dr. Beispiel"),
            Some("2026-06-30"),
            Some((14600, "EUR")),
        ),
    ),
    (
        "numbers that look like amounts",
        "Beispiel Versicherung AG | Ringstr. 9 | 10000 Musterstadt\nFamilie Muster\n\
         Kundennummer 104.233,20\nVertrag 88.120,55-7\nMusterstadt, den 5. Januar 2026\n\
         Ihr Beitrag für das Jahr 2026\nVersicherungssumme 250.000,00 EUR\n\
         Zahlbetrag EUR 1.234,56\nIBAN DE02 1203 0000 0000 2020 51\nBIC BYLADEM1001\n\
         Steuernummer 12/345/67890\n",
        (
            Some("Beispiel Versicherung AG"),
            Some("2026-01-05"),
            Some((123_456, "EUR")),
        ),
    ),
    (
        "a scan with reading errors",
        "Stadtwerke Süd GmbH\nHafenstraBe 1, I2345 Musterstadt\nFarnilie Muster\n\
         Rechnung Nr. 2O26-0934\nRechnungsdaturn: 03.09.2026\nVerbrauch 2l2 kWh\n\
         Nettobetrag 71,43 €\nMwSt. 19 % 13,57 €\nGesamtbetrag 85,O0 €\n",
        (
            Some("Stadtwerke Süd"),
            Some("2026-09-03"),
            Some((8500, "EUR")),
        ),
    ),
    (
        "a letter from school",
        "Grundschule am Park\nParkallee 12\n12345 Musterstadt\nMusterstadt, 12. Oktober 2026\n\
         Liebe Eltern,\nam 04.11.2026 fahren wir ins Museum. Die Fahrt kostet 15,00 € für jedes\n\
         Kind. Bitte geben Sie das Geld bis 28.10.2026 mit. Insgesamt fahren 24 Kinder mit.\n",
        (Some("Grundschule am Park"), Some("2026-10-12"), None),
    ),
    (
        "a bill in English",
        "Sample Water Ltd\n4 Quay Street, Sampleton\nMrs E Example\nInvoice no. 10-2231\n\
         Invoice date: 3 November 2026\nDue date: 17 November 2026\nSubtotal £120.00\n\
         VAT (20%) £24.00\nTotal due £144.00\n",
        (
            Some("Sample Water Ltd"),
            Some("2026-11-03"),
            Some((14400, "GBP")),
        ),
    ),
    (
        "a statement in dollars",
        "Example Dental Clinic\n12 Main Street\nNovember 3, 2026\nPatient: E. Example\n\
         Date of birth: 05/14/1980\nCleaning $150.00\nCrown $1,100.00\n\
         Amount due $1,250.00\nPlease pay by December 3, 2026.\n",
        (
            Some("Example Dental Clinic"),
            Some("2026-11-03"),
            Some((125_000, "USD")),
        ),
    ),
    (
        "a sender only known from other letters",
        "Malermeister Horst Beispiel\nFarbgasse 2\nFamilie Muster\n\
         Musterstadt, den 3. September 2026\nWir danken für Ihren Auftrag.\n\
         Wohnzimmer 640,00 Euro\nFlur 340,00 Euro\nEndbetrag: 980,00 Euro\n",
        (
            Some("Malermeister Horst Beispiel"),
            Some("2026-09-03"),
            Some((98_000, "EUR")),
        ),
    ),
    (
        "columns read one after the other, and a date with two readings",
        "Example Energy plc\nMr E Example\nDate: 03/04/2026\nNet\nVAT\nTotal\n£33.33\n£6.67\n\
         £40.00\nThank you.\n",
        (
            Some("Example Energy plc"),
            Some("2026-04-03"),
            Some((4000, "GBP")),
        ),
    ),
];

fn guess(text: &str) -> Paperwork {
    let (year, month, day) = TODAY;
    let today = Date::from_calendar_date(year, month, day).unwrap();
    suggest(text, &KNOWN.map(str::to_owned), today)
}

fn amount(text: &str) -> Option<(i64, String)> {
    let found = guess(text);
    found.amount_minor.zip(found.currency)
}

fn day(text: &str) -> Option<String> {
    guess(text).document_date.map(|day| day.to_string())
}

fn eur(cents: i64) -> (i64, String) {
    (cents, "EUR".to_owned())
}

#[test]
fn the_total_wins_over_other_amounts() {
    assert_eq!(
        amount("Nettobetrag 70,76 €\nMwSt. 13,44 €\nGesamtbetrag 84,20 €\n"),
        Some(eur(8420))
    );
}

/// A wrong value costs more than a missing one, so none may be wrong.
#[test]
fn ten_letters_give_no_wrong_value() {
    let (mut right, mut missing, mut wrong) = (0, Vec::new(), Vec::new());
    for (name, text, (supplier, date, money)) in LETTERS {
        let found = guess(text);
        let pairs = [
            ("sender", found.supplier, supplier.map(str::to_owned)),
            (
                "date",
                found.document_date.map(|day| day.to_string()),
                date.map(str::to_owned),
            ),
            (
                "amount",
                found
                    .amount_minor
                    .zip(found.currency)
                    .map(|(minor, code)| format!("{minor} {code}")),
                money.map(|(minor, code)| format!("{minor} {code}")),
            ),
        ];
        for (field, found, want) in pairs {
            if found == want {
                right += 1;
            } else if found.is_none() {
                missing.push((name, field));
            } else {
                wrong.push((name, field, found));
            }
        }
    }
    assert_eq!(wrong, []);
    let scan = LETTERS[4].0;
    let columns = LETTERS[9].0;
    assert_eq!(
        missing,
        [(scan, "amount"), (columns, "date"), (columns, "amount"),]
    );
    assert_eq!(right, 27);
}

#[test]
fn an_amount_is_read_as_it_is_written() {
    for (text, want) in [
        ("Gesamtbetrag 1.234,56 €", 123_456),
        ("Total EUR 1,234.56", 123_456),
        ("Gesamtbetrag (EUR): 84,20", 8420),
        ("Total: €84.20.", 8420),
        ("Gesamtbetrag 84 €", 8400),
        ("Gesamtbetrag 12,50- €", -1250),
        ("Gesamtbetrag -12,50 €", -1250),
        ("Total -€12.50", -1250),
        ("Gesamtbetrag inkl. 13,44 € MwSt. 84,20 €", 8420),
        ("Summe 70,76 € 13,44 € 84,20 €", 8420),
        ("Rechnungsbetrag\n84,20 €\nVielen Dank", 8420),
        (
            "Gesamtbetrag 84,20 €\nBereits gezahlt 50,00 €\nZu zahlen 34,20 €",
            3420,
        ),
        ("GESAMTBETRAG 0,07 €", 7),
        ("Gesamtbetrag ........84,20 €", 8420),
        ("Gesamtbetrag . . . . 84 €", 8400),
        ("Rechnung 12, Gesamtbetrag 84,20 €", 8420),
        ("Zu zahlen bis 17.11.2026\nGesamtbetrag 84,20 €", 8420),
        ("Gesamtbetrag 84,20- €", -8420),
        ("Total EUR 84,20-", -8420),
        ("Summe 70,76 €\nGesamtbetrag 84,20 €", 8420),
        ("Gesamtbetrag 84,20 € - zahlbar sofort", 8420),
        (
            "Gesamtbetrag 84,20 €\nAnzahlung 50,00 €\nZu zahlen 34,20 €",
            3420,
        ),
        (
            "Gutschrift\nGesamtbetrag inkl. -13,44 € MwSt. -84,20 €",
            -8420,
        ),
    ] {
        assert_eq!(amount(text), Some(eur(want)), "{text}");
    }
    for text in ["Total 1'234.56 CHF", "Total CHF 1’234.56"] {
        assert_eq!(amount(text), Some((123_456, "CHF".to_owned())), "{text}");
    }
    assert_eq!(amount("Total ¥ 8.420 JPY"), Some((8420, "JPY".to_owned())));
}

#[test]
fn a_doubtful_amount_is_not_suggested() {
    let guessed: Vec<_> = [
        "",
        "Gesamtbetrag",
        "Gesamtbetrag 84,20",
        "Gesamtbetrag 84,2 €",
        "Gesamtbetrag 84,-- €",
        "Gesamtbetrag 1.234 €",
        "Gesamtbetrag 1.23.456,00 €",
        "Gesamtbetrag 2 100,00 €",
        "Gesamtbetrag 84,2O €",
        "Gesamtbetrag 0,00 €",
        "Gesamtbetrag 99999999999999999999,00 €",
        "Gesamtbetrag 84,20 € oder 90,10 €",
        "Gesamtbetrag 10-20,00 €",
        "Gesamtbetrag 84,20 EUR 95,00 USD",
        "Total A$84.20",
        "Gesamtbetrag 84,20 €\nGesamtbetrag 90,10 €",
        "Gesamtbetrag netto 70,76 €",
        "Summe MwSt. 13,44 €",
        "Zwischensumme 70,76 €",
        "Gesamtbetrag abzgl. 2 % Skonto 82,52 €",
        "Gesamtbetrag 84,20 €\nIhr Guthaben 35,10 €",
        "Nettobetrag\nGesamtbetrag\n70,76 €\n\nVielen Dank",
        "MwSt. gesamt 19 %",
        "Kundennummer 104.233,20",
        // A number in parts.
        "Total EUR 1 234,56",
        "Total EUR 1 234 567,00",
        "Total EUR 1\u{a0}234,56",
        "Total .50 GBP",
        "Total EUR .50",
        "Total ....50 GBP",
        "Total EUR 84 ,20",
        "Total EUR 84, 20",
        "Total 84, 20 EUR",
        // Nothing is left to pay, or the sum has no currency: the bill is no answer then.
        "Amount due 0.00 GBP\nInvoice total 100.00 GBP",
        "Amount due\n0.00 GBP\nInvoice total 100.00 GBP",
        "Amount due 0.00\nInvoice total 100.00 GBP",
        "Amount due 50.00\nInvoice total 100.00 GBP",
        "Total incl. -10.00 GBP 90.00 GBP",
        // Other signs between the thousands.
        "Total EUR 1\u{202f}234,56",
        "Total 1\u{202f}234,56 EUR",
        "Total EUR 1\u{2009}234,56",
        "Total EUR 1\u{200b}234,56",
        "Total 1  234,56 EUR",
        "Total CHF 1´234.56",
        "Total 1‘234.56 CHF",
        // A minus that may belong to the number.
        "Total 84,20 €-",
        "Total 84,20 EUR -",
        "Total EUR 84,20 -",
        "Total 84,20 € - 10,00 €",
        "Total (84,20 €)",
        "Total (€84.20)",
        "Total 84.20 GBP CR",
        // One of two numbers cannot be read.
        "Gesamtbetrag 84,20 € oder 1 234,56 €",
        "Gesamtbetrag 84,20 € 90,1O €",
        // Two totals, and a part that is paid already.
        "Gesamtbetrag 84,20 €\nTotal 90,10 €",
        "Gutschrift\nGesamtbetrag 84,20 €\nTotal 90,10 €",
        "Gesamtbetrag 84,20 €\nAnzahlung 50,00 €",
        "Gesamtbetrag 84,20 €\nTeilzahlung 1 050,00 €",
        "Gesamtbetrag 84,20 € abzgl. Anzahlung 50,00 €\nSumme 70,76 €",
        "Invoice total 84.20 GBP\nDeposit paid 50.00 GBP",
    ]
    .into_iter()
    .filter_map(|text| Some((text, amount(text)?)))
    .collect();
    assert_eq!(guessed, []);
}

#[test]
fn the_invoice_date_wins_over_other_dates() {
    let bill = "Lieferdatum 01.10.2026\nRechnungsdatum 03.11.2026\nZahlbar bis 17.11.2026";
    assert_eq!(day(bill).as_deref(), Some("2026-11-03"));
    for text in [
        "Rechnungsdatum\n03.11.2026",
        "Datum: 3.11.26",
        "Invoice date 2026-11-03",
        "Date: 3rd November 2026",
        "Invoice date: 03.11.2026 Due date: 17.11.2026",
        "Invoice date / Rechnungsdatum: 03.11.2026",
        "Musterstadt, den 3. November 2026\nIhr Termin am 05.12.2026",
        "Nov 3, 2026",
    ] {
        assert_eq!(day(text).as_deref(), Some("2026-11-03"), "{text}");
    }
    assert_eq!(day("Date: 11/23/2026").as_deref(), Some("2026-11-23"));
}

#[test]
fn a_doubtful_date_is_not_suggested() {
    let guessed: Vec<_> = [
        "Date: 03/04/2026",
        "Rechnungsdatum 31.02.2026",
        "Rechnungsdatum 03.11.2026\nRechnungsdatum 04.11.2026",
        "Invoice date: 03.11.2026 Invoice date: 04.11.2026",
        "Datum: 03.11.2026 Datum: 04.11.2026",
        "Rechnungsdatum\n03/04/2026\nDatum 03.11.2026",
        "Invoice date: 03/04/26\nDate: 03.11.2026",
        "Rechnungsdatum 31.02.2026\nMusterstadt, 3. November 2026",
        "Musterstadt, 3. November 2026\nMusterdorf, 4. November 2026",
        "Lieferdatum\nRechnungsdatum\n01.10.2026\n03.11.2026",
        "Geburtsdatum 04.05.1980",
        "Date of birth: 4 May 1980",
        "Zahlbar bis 17.11.2026",
        "Wir haben Sie zuletzt gesprochen, das war der 12.10.2026 in Musterstadt",
        "Version 1.2.3",
        "IP 10.0.0.1",
    ]
    .into_iter()
    .filter_map(|text| Some((text, day(text)?)))
    .collect();
    assert_eq!(guessed, []);
}

#[test]
fn a_future_date_is_not_suggested() {
    assert_eq!(day("Rechnungsdatum 31.12.2026"), None);
    assert_eq!(day("Musterstadt, 3. Januar 2027"), None);
    // Somewhere it is tomorrow already.
    assert_eq!(
        day("Rechnungsdatum 30.12.2026").as_deref(),
        Some("2026-12-30")
    );
}

#[test]
fn a_known_supplier_is_recognized() {
    let sender = |text: &str| guess(text).supplier;
    // As the person wrote it, not as the letter does, and before a line with a legal form.
    for text in [
        "MALERMEISTER HORST BEISPIEL\nFarbgasse 2",
        "Sammelpost GmbH\nMalermeister Horst Beispiel, Farbgasse 2",
    ] {
        assert_eq!(
            sender(text).as_deref(),
            Some("Malermeister Horst Beispiel"),
            "{text}"
        );
    }
    // Not as a part of a word, and not far down in the letter.
    assert_eq!(sender("Parkbankbau"), None);
    let far = format!("{}Stadtwerke Süd", "Zeile\n".repeat(20));
    assert_eq!(sender(&far), None);
    for text in [
        "Familie Muster\nGartenweg 5",
        "Sehr geehrte Bank",
        "Bankverbindung: 12",
    ] {
        assert_eq!(sender(text), None, "{text}");
    }
}

#[test]
fn a_school_letter_has_no_amount() {
    assert_eq!(amount(LETTERS[5].1), None);
}

/// Only the two ends of a long text are read, and no line that the cut goes through.
#[test]
fn a_long_text_is_read_at_both_ends() {
    let filler = "Eine Zeile mit Wörtern, die nichts sagt.\n".repeat(2000);
    let end = format!("Rechnungsdatum 03.11.2026\n{filler}Gesamtbetrag 84,20 €\n");
    assert_eq!(amount(&end), Some(eur(8420)));
    assert_eq!(day(&end).as_deref(), Some("2026-11-03"));
    // The sender and the date stand on the first page only.
    let last = format!(
        "Brief\n{}Stadtwerke Süd\nRechnungsdatum 03.11.2026\n",
        "ä".repeat(20_000) + "\n"
    );
    assert_eq!(day(&last), None);
    assert_eq!(guess(&last).supplier, None);
    let middle = format!("{filler}Gesamtbetrag 84,20 €\n{filler}");
    assert_eq!(amount(&middle), None);
    let one_line = format!("Gesamtbetrag 84,20 € {}", "ä".repeat(40_000));
    assert_eq!(amount(&one_line), None);
}

/// Text from strangers: signs of several bytes, endless numbers and labels without a value.
const ODD: [&str; 20] = [
    "1",
    "1.",
    "1 ",
    "€",
    "-",
    "'",
    "’1",
    "İ",
    "ß\n",
    "Gesamtbetrag\n",
    "Datum ",
    "Gesamtbetrag 1.1",
    "03.11.",
    "\u{a0}1",
    "🏠 €",
    "GmbH ",
    "1a",
    "1ä",
    "1 .",
    "Datum 03.11.2026 ",
];

#[test]
fn odd_text_gives_nothing_and_stops() {
    for part in ODD {
        // The rules read the short text whole, and only the ends of the long one.
        for size in [16_000, 262_144] {
            let text = part.repeat(size / part.len());
            assert!(guess(&text) == Paperwork::default(), "{part}");
            let total = format!("Gesamtbetrag {text}");
            assert!(guess(&total) == Paperwork::default(), "{part}");
        }
    }
}

/// A line that is sixteen times as long takes about sixteen times as long, not 256 times.
#[test]
fn the_time_grows_with_the_line_and_not_faster() {
    let quickest = |read: &dyn Fn(&str), line: &str| {
        (0..5)
            .map(|_| {
                let start = Instant::now();
                read(line);
                start.elapsed()
            })
            .min()
            .unwrap_or_default()
    };
    let grows = |name: &str, read: &dyn Fn(&str)| {
        for part in ODD {
            let short = quickest(read, &part.repeat(1_000 / part.len()));
            let long = quickest(read, &part.repeat(16_000 / part.len()));
            assert!(long < short * 64, "{name} {part}: {short:?}, {long:?}");
        }
    };
    grows("amounts", &|line| {
        black_box(super::amounts(line));
    });
    grows("after", &|line| {
        black_box(super::after(line, &["gesamtbetrag", "datum"]));
    });
    grows("days", &|line| {
        black_box(super::days(line));
    });
}
