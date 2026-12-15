//! Unit and currency conversions for Quick Search: "5 km in miles", "72 f to c", "20 usd in eur".
//!
//! Units are worked out here. Currencies use the European Central Bank's daily reference rates
//! (through frankfurter.dev), which are fetched at most twice a day and kept in the cache folder.

use std::{collections::HashMap, path::PathBuf, time::Duration};

/// What was asked: a number and two names, as typed.
#[derive(Debug, PartialEq)]
pub struct Request {
    pub amount: f64,
    pub from: String,
    pub to: String,
}

const SEPARATORS: [&str; 4] = ["in", "to", "as", "into"];

fn number_and_rest(text: &str) -> Option<(f64, &str)> {
    let text = text.trim();
    let end = text
        .char_indices()
        .find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || *c == ',' || (*i == 0 && (*c == '-' || *c == '+'))))
        .map_or(text.len(), |(i, _)| i);
    let (digits, rest) = text.split_at(end);
    let amount: f64 = digits.replace(',', "").parse().ok()?;
    Some((amount, rest.trim()))
}

/// Split "5 km in miles" into 5, "km" and "miles". `known` says whether a name is something
/// this can convert, which settles words like "in" that are both an inch and a joining word.
pub fn parse_request(text: &str, known: impl Fn(&str) -> bool) -> Option<Request> {
    let (amount, rest) = number_and_rest(text)?;
    let words: Vec<&str> = rest.split_whitespace().collect();
    for (at, word) in words.iter().enumerate() {
        if at == 0 || at + 1 >= words.len() || !SEPARATORS.contains(&word.to_lowercase().as_str()) {
            continue;
        }
        let (from, to) = (words[..at].join(" "), words[at + 1..].join(" "));
        if known(&from) && known(&to) {
            return Some(Request { amount, from, to });
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Length,
    Mass,
    Volume,
    Time,
    Speed,
    Data,
    Area,
    Temperature,
}

/// Names for a unit, its size in the base unit of its kind (metres, kilograms, litres, seconds,
/// metres a second, bytes, square metres), and how to show it.
struct Unit {
    names: &'static [&'static str],
    kind: Kind,
    size: f64,
    label: &'static str,
}

const UNITS: &[Unit] = &[
    Unit { names: &["mm", "millimeter", "millimeters", "millimetre", "millimetres"], kind: Kind::Length, size: 0.001, label: "mm" },
    Unit { names: &["cm", "centimeter", "centimeters", "centimetre", "centimetres"], kind: Kind::Length, size: 0.01, label: "cm" },
    Unit { names: &["m", "meter", "meters", "metre", "metres"], kind: Kind::Length, size: 1.0, label: "m" },
    Unit { names: &["km", "kilometer", "kilometers", "kilometre", "kilometres"], kind: Kind::Length, size: 1000.0, label: "km" },
    Unit { names: &["in", "inch", "inches"], kind: Kind::Length, size: 0.0254, label: "in" },
    Unit { names: &["ft", "foot", "feet"], kind: Kind::Length, size: 0.3048, label: "ft" },
    Unit { names: &["yd", "yard", "yards"], kind: Kind::Length, size: 0.9144, label: "yd" },
    Unit { names: &["mi", "mile", "miles"], kind: Kind::Length, size: 1609.344, label: "mi" },
    Unit { names: &["mg", "milligram", "milligrams"], kind: Kind::Mass, size: 1e-6, label: "mg" },
    Unit { names: &["g", "gram", "grams"], kind: Kind::Mass, size: 0.001, label: "g" },
    Unit { names: &["kg", "kilo", "kilos", "kilogram", "kilograms"], kind: Kind::Mass, size: 1.0, label: "kg" },
    Unit { names: &["t", "tonne", "tonnes"], kind: Kind::Mass, size: 1000.0, label: "t" },
    Unit { names: &["oz", "ounce", "ounces"], kind: Kind::Mass, size: 0.028_349_523_125, label: "oz" },
    Unit { names: &["lb", "lbs", "pound", "pounds"], kind: Kind::Mass, size: 0.453_592_37, label: "lb" },
    Unit { names: &["st", "stone", "stones"], kind: Kind::Mass, size: 6.350_293_18, label: "st" },
    Unit { names: &["ml", "milliliter", "milliliters", "millilitre", "millilitres"], kind: Kind::Volume, size: 0.001, label: "ml" },
    Unit { names: &["cl", "centiliter", "centilitre", "centilitres"], kind: Kind::Volume, size: 0.01, label: "cl" },
    Unit { names: &["l", "liter", "liters", "litre", "litres"], kind: Kind::Volume, size: 1.0, label: "l" },
    Unit { names: &["tsp", "teaspoon", "teaspoons"], kind: Kind::Volume, size: 0.004_928_921_593_75, label: "tsp" },
    Unit { names: &["tbsp", "tablespoon", "tablespoons"], kind: Kind::Volume, size: 0.014_786_764_781_25, label: "tbsp" },
    Unit { names: &["fl oz", "floz", "fluid ounce", "fluid ounces"], kind: Kind::Volume, size: 0.029_573_529_562_5, label: "fl oz" },
    Unit { names: &["cup", "cups"], kind: Kind::Volume, size: 0.236_588_236_5, label: "cup" },
    Unit { names: &["pt", "pint", "pints"], kind: Kind::Volume, size: 0.473_176_473, label: "pt" },
    Unit { names: &["qt", "quart", "quarts"], kind: Kind::Volume, size: 0.946_352_946, label: "qt" },
    Unit { names: &["gal", "gallon", "gallons"], kind: Kind::Volume, size: 3.785_411_784, label: "gal" },
    Unit { names: &["ms", "millisecond", "milliseconds"], kind: Kind::Time, size: 0.001, label: "ms" },
    Unit { names: &["s", "sec", "secs", "second", "seconds"], kind: Kind::Time, size: 1.0, label: "s" },
    Unit { names: &["min", "mins", "minute", "minutes"], kind: Kind::Time, size: 60.0, label: "min" },
    Unit { names: &["h", "hr", "hrs", "hour", "hours"], kind: Kind::Time, size: 3600.0, label: "h" },
    Unit { names: &["d", "day", "days"], kind: Kind::Time, size: 86400.0, label: "days" },
    Unit { names: &["wk", "week", "weeks"], kind: Kind::Time, size: 604_800.0, label: "weeks" },
    Unit { names: &["m/s", "mps"], kind: Kind::Speed, size: 1.0, label: "m/s" },
    Unit { names: &["km/h", "kmh", "kph", "kmph"], kind: Kind::Speed, size: 1.0 / 3.6, label: "km/h" },
    Unit { names: &["mph", "mi/h"], kind: Kind::Speed, size: 0.447_04, label: "mph" },
    Unit { names: &["kn", "kt", "knot", "knots"], kind: Kind::Speed, size: 0.514_444_444, label: "knots" },
    Unit { names: &["ft/s", "fps"], kind: Kind::Speed, size: 0.3048, label: "ft/s" },
    Unit { names: &["bit", "bits"], kind: Kind::Data, size: 0.125, label: "bits" },
    Unit { names: &["byte", "bytes"], kind: Kind::Data, size: 1.0, label: "bytes" },
    Unit { names: &["kb", "kilobyte", "kilobytes"], kind: Kind::Data, size: 1e3, label: "kB" },
    Unit { names: &["mb", "megabyte", "megabytes"], kind: Kind::Data, size: 1e6, label: "MB" },
    Unit { names: &["gb", "gigabyte", "gigabytes"], kind: Kind::Data, size: 1e9, label: "GB" },
    Unit { names: &["tb", "terabyte", "terabytes"], kind: Kind::Data, size: 1e12, label: "TB" },
    Unit { names: &["kib", "kibibyte", "kibibytes"], kind: Kind::Data, size: 1024.0, label: "KiB" },
    Unit { names: &["mib", "mebibyte", "mebibytes"], kind: Kind::Data, size: 1_048_576.0, label: "MiB" },
    Unit { names: &["gib", "gibibyte", "gibibytes"], kind: Kind::Data, size: 1_073_741_824.0, label: "GiB" },
    Unit { names: &["tib", "tebibyte", "tebibytes"], kind: Kind::Data, size: 1_099_511_627_776.0, label: "TiB" },
    Unit { names: &["m2", "m²", "sqm", "square meter", "square meters", "square metre", "square metres"], kind: Kind::Area, size: 1.0, label: "m²" },
    Unit { names: &["km2", "km²", "square kilometer", "square kilometers"], kind: Kind::Area, size: 1e6, label: "km²" },
    Unit { names: &["ha", "hectare", "hectares"], kind: Kind::Area, size: 1e4, label: "ha" },
    Unit { names: &["ft2", "ft²", "sqft", "sq ft", "square foot", "square feet"], kind: Kind::Area, size: 0.092_903_04, label: "ft²" },
    Unit { names: &["acre", "acres"], kind: Kind::Area, size: 4046.856_422_4, label: "acres" },
    Unit { names: &["c", "°c", "celsius", "centigrade"], kind: Kind::Temperature, size: 1.0, label: "°C" },
    Unit { names: &["f", "°f", "fahrenheit"], kind: Kind::Temperature, size: 1.0, label: "°F" },
    Unit { names: &["k", "kelvin"], kind: Kind::Temperature, size: 1.0, label: "K" },
];

fn unit(name: &str) -> Option<&'static Unit> {
    let name = name.trim().to_lowercase();
    UNITS.iter().find(|u| u.names.contains(&name.as_str()))
}

pub fn is_unit(name: &str) -> bool {
    unit(name).is_some()
}

fn to_celsius(value: f64, label: &str) -> f64 {
    match label {
        "°F" => (value - 32.0) * 5.0 / 9.0,
        "K" => value - 273.15,
        _ => value,
    }
}

fn from_celsius(value: f64, label: &str) -> f64 {
    match label {
        "°F" => value * 9.0 / 5.0 + 32.0,
        "K" => value + 273.15,
        _ => value,
    }
}

/// How a number reads best: six significant figures, no trailing zeros, no exponent.
pub fn show(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let digits = 5 - value.abs().log10().floor() as i32;
    let places = digits.clamp(0, 9) as usize;
    let text = format!("{value:.places$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text };
    if text == "-0" { "0".into() } else { text }
}

/// The answer and a line saying what was asked, or `None` if the two are not the same kind of thing.
pub fn convert_units(request: &Request) -> Option<(String, String)> {
    let (from, to) = (unit(&request.from)?, unit(&request.to)?);
    if from.kind != to.kind {
        return None;
    }
    let value = if from.kind == Kind::Temperature {
        from_celsius(to_celsius(request.amount, from.label), to.label)
    } else {
        request.amount * from.size / to.size
    };
    Some((format!("{} {}", show(value), to.label), format!("{} {}", show(request.amount), from.label)))
}

// ---- Currencies

/// The ones the European Central Bank publishes.
const CURRENCIES: &[&str] = &[
    "AUD", "BGN", "BRL", "CAD", "CHF", "CNY", "CZK", "DKK", "EUR", "GBP", "HKD", "HUF", "IDR", "ILS", "INR", "ISK",
    "JPY", "KRW", "MXN", "MYR", "NOK", "NZD", "PHP", "PLN", "RON", "SEK", "SGD", "THB", "TRY", "USD", "ZAR",
];

pub fn is_currency(name: &str) -> bool {
    let name = name.trim().to_uppercase();
    CURRENCIES.contains(&name.as_str())
}

/// Rates against the euro, as in `{"base":"EUR","rates":{"USD":1.08,"JPY":160.1}}`.
pub fn parse_rates(text: &str) -> HashMap<String, f64> {
    let mut rates = HashMap::new();
    let Some(start) = text.find("\"rates\"") else { return rates };
    let Some(open) = text[start..].find('{') else { return rates };
    let body = &text[start + open + 1..];
    let body = &body[..body.find('}').unwrap_or(body.len())];
    for pair in body.split(',') {
        let Some((code, value)) = pair.split_once(':') else { continue };
        let code = code.trim().trim_matches('"');
        if let Ok(value) = value.trim().parse::<f64>() {
            if code.len() == 3 && value > 0.0 && value.is_finite() {
                rates.insert(code.to_uppercase(), value);
            }
        }
    }
    // The euro is what the others are against.
    if !rates.is_empty() {
        rates.insert("EUR".into(), 1.0);
    }
    rates
}

pub fn convert_currency(request: &Request, rates: &HashMap<String, f64>) -> Option<(String, String)> {
    let (from, to) = (request.from.trim().to_uppercase(), request.to.trim().to_uppercase());
    let value = request.amount / rates.get(&from)? * rates.get(&to)?;
    Some((format!("{} {to}", show_money(value)), format!("{} {from}", show_money(request.amount))))
}

fn show_money(value: f64) -> String {
    // Two places for ordinary sums, more for tiny ones.
    let text = if value.abs() >= 0.1 { format!("{value:.2}") } else { show(value) };
    let (whole, fraction) = text.split_once('.').map_or((text.as_str(), None), |(w, f)| (w, Some(f)));
    let negative = whole.starts_with('-');
    let digits: Vec<char> = whole.trim_start_matches('-').chars().collect();
    let mut grouped = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(*c);
    }
    format!("{}{grouped}{}", if negative { "-" } else { "" }, fraction.map_or(String::new(), |f| format!(".{f}")))
}

pub fn rates_file() -> PathBuf {
    crate::dirs::cache().join("valkyrie").join("rates.json")
}

/// The rates last fetched, and whether they are old enough to fetch again.
pub fn cached_rates() -> (HashMap<String, f64>, bool) {
    let path = rates_file();
    let rates = std::fs::read_to_string(&path).map(|t| parse_rates(&t)).unwrap_or_default();
    let old = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| age > Duration::from_secs(12 * 3600));
    let stale = old || rates.is_empty();
    (rates, stale)
}

/// Ask for fresh rates and keep them. Slow: run it away from the interface.
pub fn fetch_rates() -> bool {
    let Some(text) = crate::run::output("curl", &["-sf", "--max-time", "8", "https://api.frankfurter.dev/v1/latest"])
    else {
        return false;
    };
    if parse_rates(&text).is_empty() {
        return false;
    }
    let path = rates_file();
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
    std::fs::write(path, text).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Option<(String, String)> {
        convert_units(&parse_request(text, is_unit)?)
    }

    #[test]
    fn lengths_masses_and_volumes() {
        assert_eq!(units("5 km in miles"), Some(("3.10686 mi".into(), "5 km".into())));
        assert_eq!(units("1 mile to km").unwrap().0, "1.60934 km");
        assert_eq!(units("6 ft to cm").unwrap().0, "182.88 cm");
        assert_eq!(units("2.5 kg to lb").unwrap().0, "5.51156 lb");
        assert_eq!(units("1 gal in l").unwrap().0, "3.78541 l");
        assert_eq!(units("2 cups to ml").unwrap().0, "473.176 ml");
        assert_eq!(units("100 mph to km/h").unwrap().0, "160.934 km/h");
        assert_eq!(units("1 gb to mb").unwrap().0, "1000 MB");
        assert_eq!(units("1 gib to mib").unwrap().0, "1024 MiB");
        assert_eq!(units("2 hours in minutes").unwrap().0, "120 min");
    }

    #[test]
    fn temperatures_are_not_just_scaled() {
        assert_eq!(units("72 f to c").unwrap().0, "22.2222 °C");
        assert_eq!(units("100 c to f").unwrap().0, "212 °F");
        assert_eq!(units("0 c in k").unwrap().0, "273.15 K");
        assert_eq!(units("-40 c to f").unwrap().0, "-40 °F");
    }

    #[test]
    fn in_can_be_inches_or_a_joining_word() {
        assert_eq!(units("5 in to cm").unwrap().0, "12.7 cm");
        assert_eq!(units("5 in in cm").unwrap().0, "12.7 cm");
        assert_eq!(units("12 cm in in").unwrap().0, "4.72441 in");
        assert_eq!(units("1,000 m to km").unwrap().0, "1 km");
    }

    #[test]
    fn things_that_are_not_conversions_are_left_alone() {
        for text in ["", "firefox", "5 km", "5 km in kg", "km in miles", "5 apples in pears", "to the moon", "2 + 3"] {
            assert_eq!(units(text), None, "{text:?}");
        }
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(show(3.0), "3");
        assert_eq!(show(0.5), "0.5");
        assert_eq!(show(1234.5678), "1234.57");
        assert_eq!(show(0.000_123_456_78), "0.000123457");
        assert_eq!(show(-0.0), "0");
        assert_eq!(show(123_456_789.0), "123456789");
    }

    const SAMPLE: &str = r#"{"amount":1.0,"base":"EUR","date":"2026-12-08","rates":{"AUD":1.6,"JPY":160.0,"USD":1.25}}"#;

    #[test]
    fn rates_are_read_from_the_answer() {
        let rates = parse_rates(SAMPLE);
        assert_eq!(rates.len(), 4);
        assert_eq!(rates["USD"], 1.25);
        assert_eq!(rates["EUR"], 1.0);
        assert!(parse_rates("").is_empty());
        assert!(parse_rates("<html>not json</html>").is_empty());
        assert!(parse_rates(r#"{"rates":{"USD":"x","EURO":2,"JPY":-1}}"#).is_empty());
    }

    #[test]
    fn currencies_cross_through_the_euro() {
        let rates = parse_rates(SAMPLE);
        let ask = |t: &str| convert_currency(&parse_request(t, is_currency).unwrap(), &rates);
        assert_eq!(ask("20 usd in eur"), Some(("16.00 EUR".into(), "20.00 USD".into())));
        assert_eq!(ask("100 eur to jpy").unwrap().0, "16,000.00 JPY");
        assert_eq!(ask("125 usd to jpy").unwrap().0, "16,000.00 JPY");
        // A currency the rates do not have.
        assert_eq!(ask("5 usd to gbp"), None);
        assert!(is_currency("usd") && is_currency("EUR") && !is_currency("km"));
    }

    #[test]
    fn money_has_commas_and_two_places() {
        assert_eq!(show_money(1234567.891), "1,234,567.89");
        assert_eq!(show_money(12.0), "12.00");
        assert_eq!(show_money(0.0123456), "0.0123456");
        assert_eq!(show_money(-9876.5), "-9,876.50");
    }
}
