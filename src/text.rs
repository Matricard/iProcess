//! Language and number formatting. English, or French when macOS is in French.

use objc2_foundation::NSLocale;
use std::sync::OnceLock;

fn french() -> bool {
    static FRENCH: OnceLock<bool> = OnceLock::new();
    *FRENCH.get_or_init(|| {
        NSLocale::preferredLanguages()
            .firstObject()
            .is_some_and(|language| language.to_string().starts_with("fr"))
    })
}

pub fn tr<'a>(english: &'a str, french_text: &'a str) -> &'a str {
    if french() { french_text } else { english }
}

fn decimal(text: String) -> String {
    if french() {
        text.replace('.', ",")
    } else {
        text
    }
}

/// Binary units, like Activity Monitor and the RAM size on the box.
pub fn bytes(value: f32) -> String {
    let units = if french() {
        ["o", "Ko", "Mo", "Go", "To"]
    } else {
        ["B", "KB", "MB", "GB", "TB"]
    };
    let (mut value, mut unit) = (value.abs(), 0);
    while value >= 999.5 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let digits = match unit {
        0..=1 => 0,
        2 => usize::from(value < 9.95),
        _ => {
            if value < 9.95 {
                2
            } else {
                1
            }
        }
    };
    decimal(format!("{value:.digits$} {}", units[unit]))
}

/// Decimal units, like Finder and the label on a drive.
pub fn capacity(value: u64) -> String {
    let gigabytes = value as f64 / 1e9;
    let unit = if french() { "Go" } else { "GB" };
    decimal(format!("{gigabytes:.0} {unit}"))
}

/// Days, hours and minutes, without the units that are zero at the front.
pub fn duration(time: std::time::Duration) -> String {
    let minutes = time.as_secs() / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes:02} min"),
        _ => format!("{days} {} {hours} h {minutes:02} min", tr("d", "j")),
    }
}

pub fn ago(seconds: usize) -> String {
    let time = match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s:02} s"),
    };
    if french() {
        format!("Il y a {time}")
    } else {
        format!("{time} ago")
    }
}

pub fn rate(value: f32) -> String {
    format!("{}/s", bytes(value))
}

pub fn percent(share: f32) -> String {
    let value = share * 100.0;
    let text = if value < 9.95 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    };
    decimal(text + if french() { " %" } else { "%" })
}
