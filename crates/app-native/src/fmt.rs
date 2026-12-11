//! Hours, dates, sizes and colours as the page wrote them (app.js: fmtPlayed, fmtWhen, fmtSize, initials, luminance).

use crate::i18n::{is_pt, t, tv};

/// A number with at most `digits` decimals, in the language's style (pt-BR "1.234,5", en-US "1,234.5").
pub fn number(v: f64, digits: u32) -> String {
    let p = 10f64.powi(digits as i32);
    let r = (v * p).round() / p;
    let neg = r < 0.0;
    let r = r.abs();
    let int = r.trunc() as u64;
    let mut frac = ((r - r.trunc()) * p).round() as u64;
    let mut int = int;
    if frac as f64 >= p {
        int += 1;
        frac = 0;
    }
    let (thousands, decimal) = if is_pt() { ('.', ',') } else { (',', '.') };
    let digits_s = int.to_string();
    let mut out = String::new();
    for (i, c) in digits_s.chars().enumerate() {
        if i > 0 && (digits_s.len() - i) % 3 == 0 {
            out.push(thousands);
        }
        out.push(c);
    }
    if digits > 0 && frac > 0 {
        let mut f = format!("{:0width$}", frac, width = digits as usize);
        while f.ends_with('0') {
            f.pop();
        }
        out.push(decimal);
        out.push_str(&f);
    }
    if neg { format!("-{out}") } else { out }
}

pub fn played(min: i64) -> String {
    if min <= 0 {
        return t("never");
    }
    if min < 60 {
        return tv("minutes", &[("n", &min.to_string())]);
    }
    let h = min as f64 / 60.0;
    let n = if h < 10.0 { number(h, 1) } else { number(h.round(), 0) };
    tv("hours", &[("n", &n)])
}

/// Unix time of today's local midnight.
pub fn local_midnight() -> i64 {
    use win::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use win::Win32::System::SystemInformation::GetLocalTime;
    use win::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    unsafe {
        let mut local: SYSTEMTIME = GetLocalTime();
        local.wHour = 0;
        local.wMinute = 0;
        local.wSecond = 0;
        local.wMilliseconds = 0;
        let mut utc = SYSTEMTIME::default();
        if TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).is_err() {
            let now = acervo_core::util::now_secs();
            return now - now.rem_euclid(86400);
        }
        let mut ft = FILETIME::default();
        let _ = SystemTimeToFileTime(&utc, &mut ft);
        let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
        (ticks / 10_000_000) as i64 - 11_644_473_600
    }
}

pub fn when(ts: Option<i64>) -> String {
    let Some(ts) = ts.filter(|v| *v > 0) else { return t("never") };
    let d0 = local_midnight();
    let days = ((d0 - ts) as f64 / 86400.0).floor() as i64 + 1;
    if ts >= d0 {
        return t("today");
    }
    if days <= 1 {
        return t("yesterday");
    }
    let r = |x: f64| (x.round() as i64).to_string();
    if days < 14 {
        return tv("days.ago", &[("n", &days.to_string())]);
    }
    if days < 60 {
        return tv("weeks.ago", &[("n", &r(days as f64 / 7.0))]);
    }
    if days < 365 {
        return tv("months.ago", &[("n", &r(days as f64 / 30.0))]);
    }
    tv("years.ago", &[("n", &r(days as f64 / 365.0))])
}

pub fn size(b: Option<u64>) -> String {
    let Some(b) = b.filter(|v| *v > 0) else { return String::new() };
    let gb = b as f64 / 1024f64.powi(3);
    if gb >= 1.0 {
        return format!("{} GB", number(gb, if gb < 100.0 { 1 } else { 0 }));
    }
    format!("{} MB", number(((b as f64 / 1024f64.powi(2)).round()).max(1.0), 0))
}

/// Up to two initials, from letters and digits only.
pub fn initials(name: &str) -> String {
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    clean.split_whitespace().take(2).filter_map(|w| w.chars().next()).flat_map(|c| c.to_uppercase()).collect()
}

/// "#rrggbb" to 0..1 channels.
pub fn hex(c: &str) -> Option<(f32, f32, f32)> {
    let c = c.strip_prefix('#')?;
    if c.len() != 6 || !c.chars().all(|x| x.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(c, 16).ok()?;
    Some((((n >> 16) & 255) as f32 / 255.0, ((n >> 8) & 255) as f32 / 255.0, (n & 255) as f32 / 255.0))
}

pub fn luminance(c: (f32, f32, f32)) -> f32 {
    let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(c.0) + 0.7152 * f(c.1) + 0.0722 * f(c.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_both_languages() {
        crate::i18n::set_language("pt");
        assert_eq!(number(1234.56, 1), "1.234,6");
        assert_eq!(number(3.0, 1), "3");
        assert_eq!(played(90), "1,5 h".replace("1,5 h", &tv("hours", &[("n", "1,5")])));
        crate::i18n::set_language("en");
        assert_eq!(number(1234.56, 1), "1,234.6");
        assert_eq!(size(Some(5 * 1024 * 1024 * 1024)), "5 GB");
        crate::i18n::set_language("pt");
    }

    #[test]
    fn initials_and_colour() {
        assert_eq!(initials("caverna de teste"), "CD");
        assert_eq!(initials("A: B"), "AB");
        assert!(luminance(hex("#f2f3f5").unwrap()) > 0.3);
        assert!(luminance(hex("#203040").unwrap()) < 0.3);
    }
}
