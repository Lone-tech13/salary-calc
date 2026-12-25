use chrono::{Datelike, Duration, NaiveDate};
use crate::models::{Month, MonthData};

pub enum Kind {
    Fixed(Month, u8),
    OrthodoxEaster,
    CatholicEaster,
    Radunitsa,
}
pub struct Def {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
}
pub const DEFS: &[Def] = &[
    Def { id: "new_year",         name: "New Year's Day",              kind: Kind::Fixed(Month::January, 1) },
    Def { id: "new_year_2",       name: "New Year's Day (Day 2)",       kind: Kind::Fixed(Month::January, 2) },
    Def { id: "orth_christmas",   name: "Orthodox Christmas",           kind: Kind::Fixed(Month::January, 7) },
    Def { id: "womens_day",       name: "Women's Day",                  kind: Kind::Fixed(Month::March, 8) },
    Def { id: "cath_easter",      name: "Catholic Easter",              kind: Kind::CatholicEaster },
    Def { id: "orth_easter",      name: "Orthodox Easter",              kind: Kind::OrthodoxEaster },
    Def { id: "radunitsa",        name: "Radunitsa",                    kind: Kind::Radunitsa },
    Def { id: "labour_day",       name: "Labour Day",                   kind: Kind::Fixed(Month::May, 1) },
    Def { id: "victory_day",      name: "Victory Day",                  kind: Kind::Fixed(Month::May, 9) },
    Def { id: "independence_day", name: "Independence Day",             kind: Kind::Fixed(Month::July, 3) },
    Def { id: "october_rev",      name: "October Revolution Day",       kind: Kind::Fixed(Month::November, 7) },
    Def { id: "cath_christmas",   name: "Catholic Christmas",           kind: Kind::Fixed(Month::December, 25) },
];

pub struct Resolved {
    pub id: &'static str,
    pub name: &'static str,
    pub day: u8,
    pub floating: bool,
}

pub fn for_month(year: i32, month: Month) -> Vec<Resolved> {
    DEFS.iter().filter_map(|d| {
        let (m, day) = resolve(&d.kind, year);
        if m != month { return None; }
        let floating = matches!(d.kind, Kind::OrthodoxEaster | Kind::CatholicEaster | Kind::Radunitsa);
        Some(Resolved { id: d.id, name: d.name, day, floating })
    }).collect()
}

pub fn is_enabled(md: &MonthData, year: i32, month: Month, day: u8) -> bool {
    for h in for_month(year, month) {
        if h.day == day && md.holiday_overrides.get(h.id).copied().unwrap_or(true) {
            return true;
        }
    }
    false
}

fn resolve(kind: &Kind, year: i32) -> (Month, u8) {
    match kind {
        Kind::Fixed(m, d) => (*m, *d),
        Kind::CatholicEaster => gregorian_easter(year),
        Kind::OrthodoxEaster => orthodox_easter(year),
        Kind::Radunitsa => {
            let (m, d) = orthodox_easter(year);
            let date = NaiveDate::from_ymd_opt(year, m.index() + 1, d as u32).unwrap()
                + Duration::days(9);
            (Month::from_index(date.month0() as u8), date.day() as u8)
        }
    }
}

fn gregorian_easter(year: i32) -> (Month, u8) {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19*a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2*e + 2*i - h - k) % 7;
    let m = (a + 11*h + 22*l) / 451;
    let month = (h + l - 7*m + 114) / 31;
    let day   = ((h + l - 7*m + 114) % 31) + 1;
    (Month::from_index((month - 1) as u8), day as u8)
}

fn orthodox_easter(year: i32) -> (Month, u8) {
    let a = year % 4;
    let b = year % 7;
    let c = year % 19;
    let d = (19*c + 15) % 30;
    let e = (2*a + 4*b - d + 34) % 7;
    let julian_month = (d + e + 114) / 31;
    let julian_day   = ((d + e + 114) % 31) + 1;
    let julian = NaiveDate::from_ymd_opt(year, julian_month as u32, julian_day as u32).unwrap();
    let greg = julian + Duration::days(13);
    (Month::from_index(greg.month0() as u8), greg.day() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn orth_easter_2025() { let (m, d) = orthodox_easter(2025); assert_eq!((m, d), (Month::April, 20)); }
    #[test] fn orth_easter_2026() { let (m, d) = orthodox_easter(2026); assert_eq!((m, d), (Month::April, 12)); }
    #[test] fn cath_easter_2025() { let (m, d) = gregorian_easter(2025); assert_eq!((m, d), (Month::April, 20)); }
    #[test] fn radunitsa_2025() { let (m, d) = resolve(&Kind::Radunitsa, 2025); assert_eq!((m, d), (Month::April, 29)); }
    #[test] fn radunitsa_2027() { let (m, d) = resolve(&Kind::Radunitsa, 2027); assert_eq!((m, d), (Month::May, 11)); }

    #[test]
    fn holiday_names_are_in_english() {
        let names: Vec<&str> = DEFS.iter().map(|def| def.name).collect();
        assert_eq!(
            names,
            [
                "New Year's Day",
                "New Year's Day (Day 2)",
                "Orthodox Christmas",
                "Women's Day",
                "Catholic Easter",
                "Orthodox Easter",
                "Radunitsa",
                "Labour Day",
                "Victory Day",
                "Independence Day",
                "October Revolution Day",
                "Catholic Christmas",
            ]
        );
    }
}
