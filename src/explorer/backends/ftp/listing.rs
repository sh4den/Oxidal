use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::explorer::SftpEntry;

pub(super) fn plain_absolute(path: &str) -> Option<String> {
    if !path.starts_with('/')
        || path
            .split('/')
            .any(|segment| segment == "." || segment == "..")
    {
        return None;
    }
    let trimmed = path.trim_end_matches('/');
    Some(if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    })
}

pub(super) fn parse_pwd(text: &str) -> Option<String> {
    let line = text.lines().next()?;
    let start = line.find('"')? + 1;
    let mut path = String::new();
    let mut chars = line[start..].chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            if chars.peek() == Some(&'"') {
                chars.next();
                path.push('"');
            } else {
                return Some(path);
            }
        } else {
            path.push(c);
        }
    }
    None
}

pub(super) fn parse_epsv(text: &str) -> Option<u16> {
    let start = text.find('(')? + 1;
    let end = start + text[start..].find(')')?;
    let inner = &text[start..end];
    let delimiter = inner.chars().next()?;
    inner
        .split(delimiter)
        .rfind(|part| !part.is_empty())?
        .parse()
        .ok()
}

pub(super) fn parse_pasv(text: &str) -> Option<u16> {
    let body = match text.find('(') {
        Some(open) => &text[open + 1..],
        None => text.get(4..)?,
    };
    let numbers: Vec<u16> = body
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .take(6)
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let [_, _, _, _, high, low] = numbers.as_slice() else {
        return None;
    };
    if *high > 255 || *low > 255 {
        return None;
    }
    Some(high * 256 + low)
}

pub(super) fn parse_listing(
    raw: &[u8],
    parse: impl Fn(&str) -> Option<SftpEntry>,
) -> Vec<SftpEntry> {
    String::from_utf8_lossy(raw)
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty())
        .filter_map(parse)
        .collect()
}

pub(super) fn empty_entry(name: String) -> SftpEntry {
    SftpEntry {
        name,
        path: String::new(),
        is_dir: false,
        is_symlink: false,
        size: 0,
        modified: None,
        accessed: None,
        permissions: None,
        owner: None,
        group: None,
    }
}

pub(super) fn parse_mlsd_line(line: &str) -> Option<SftpEntry> {
    let (facts, name) = line.split_once(' ')?;
    if name.is_empty() {
        return None;
    }
    let mut entry = empty_entry(name.to_string());
    let mut uid = None;
    let mut gid = None;
    for fact in facts.split(';').filter(|fact| !fact.is_empty()) {
        let (key, value) = fact.split_once('=')?;
        match key.to_ascii_lowercase().as_str() {
            "type" => {
                let value = value.to_ascii_lowercase();
                match value.as_str() {
                    "cdir" | "pdir" => return None,
                    "dir" => entry.is_dir = true,
                    _ if value.starts_with("os.unix=slink") || value == "os.unix=symlink" => {
                        entry.is_symlink = true
                    }
                    _ => {}
                }
            }
            "size" | "sizd" => entry.size = value.parse().unwrap_or(0),
            "modify" => entry.modified = parse_mlsd_time(value),
            "unix.mode" => entry.permissions = u32::from_str_radix(value, 8).ok(),
            "unix.owner" | "unix.ownername" | "unix.user" => entry.owner = Some(value.to_string()),
            "unix.group" | "unix.groupname" => entry.group = Some(value.to_string()),
            "unix.uid" => uid = Some(value.to_string()),
            "unix.gid" => gid = Some(value.to_string()),
            _ => {}
        }
    }
    entry.owner = entry.owner.or(uid);
    entry.group = entry.group.or(gid);
    Some(entry)
}

pub(super) fn civil_date(year: i32, month: u32, day: u32) -> Option<Date> {
    Date::new(
        year.try_into().ok()?,
        month.try_into().ok()?,
        day.try_into().ok()?,
    )
    .ok()
}

pub(super) fn utc_seconds(date: Date, hour: u32, minute: u32, second: u32) -> Option<u64> {
    let time = Time::new(
        hour.try_into().ok()?,
        minute.try_into().ok()?,
        second.try_into().ok()?,
        0,
    )
    .ok()?;
    let zoned = date
        .to_datetime(time)
        .to_zoned_datetime(TimeZone::UTC)
        .ok()?;
    u64::try_from(zoned.timestamp().as_second()).ok()
}

pub(super) fn parse_mlsd_time(value: &str) -> Option<u64> {
    let stamp = value.get(..14)?;
    if !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let field = |range: std::ops::Range<usize>| stamp[range].parse::<u32>().ok();
    let date = civil_date(
        i32::try_from(field(0..4)?).ok()?,
        field(4..6)?,
        field(6..8)?,
    )?;
    utc_seconds(date, field(8..10)?, field(10..12)?, field(12..14)?)
}

pub(super) fn tokens(line: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (ix, c) in line.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                out.push((s, &line[s..ix]));
                start = None;
            }
            (false, None) => start = Some(ix),
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, &line[s..]));
    }
    out
}

pub(super) fn month_number(token: &str) -> Option<u32> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let lower = token.to_ascii_lowercase();
    MONTHS
        .iter()
        .position(|month| *month == lower)
        .map(|ix| ix as u32 + 1)
}

pub(super) fn parse_list_line(line: &str, today: Date) -> Option<SftpEntry> {
    parse_unix_line(line, today).or_else(|| parse_dos_line(line))
}

pub(super) fn parse_mode(perms: &str) -> Option<u32> {
    let bits = perms.get(1..10)?;
    let mut mode = 0u32;
    for (ix, c) in bits.chars().enumerate() {
        let bit = 1 << (8 - ix);
        match (ix % 3, c) {
            (_, '-') => {}
            (0, 'r') | (1, 'w') | (2, 'x' | 's' | 't') => mode |= bit,
            (2, 'S' | 'T') => {}
            _ => return None,
        }
    }
    Some(mode)
}

pub(super) fn parse_unix_line(line: &str, today: Date) -> Option<SftpEntry> {
    let parts = tokens(line);
    let perms = parts.first()?.1;
    let kind = perms.chars().next()?;
    if !"-dlbcps".contains(kind) {
        return None;
    }
    let mode = parse_mode(perms)?;

    let month_ix = (3..parts.len().saturating_sub(3)).find(|&ix| {
        month_number(parts[ix].1).is_some() && parts[ix - 1].1.bytes().all(|b| b.is_ascii_digit())
    })?;
    let month = month_number(parts[month_ix].1)?;
    let day: u32 = parts[month_ix + 1].1.parse().ok()?;
    let year_or_time = parts[month_ix + 2].1;
    let size: u64 = parts[month_ix - 1].1.parse().ok()?;
    let name_start = parts.get(month_ix + 3)?.0;
    let mut name = line[name_start..].to_string();

    let modified = if let Some((hour, minute)) = year_or_time.split_once(':') {
        let year = i32::from(today.year());
        let mut date = civil_date(year, month, day)?;
        if date > today.tomorrow().ok()? {
            date = civil_date(year - 1, month, day)?;
        }
        utc_seconds(date, hour.parse().ok()?, minute.parse().ok()?, 0)
    } else {
        utc_seconds(civil_date(year_or_time.parse().ok()?, month, day)?, 0, 0, 0)
    };

    let is_symlink = kind == 'l';
    if is_symlink && let Some((link, _)) = name.split_once(" -> ") {
        name = link.to_string();
    }

    let between = &parts[2..month_ix - 1];
    let mut entry = empty_entry(name);
    entry.is_dir = kind == 'd';
    entry.is_symlink = is_symlink;
    entry.size = size;
    entry.modified = modified;
    entry.permissions = Some(mode);
    entry.owner = between.first().map(|(_, owner)| owner.to_string());
    entry.group = between.get(1).map(|(_, group)| group.to_string());
    Some(entry)
}

pub(super) fn parse_dos_line(line: &str) -> Option<SftpEntry> {
    let parts = tokens(line);
    let (_, date) = *parts.first()?;
    let (_, time) = *parts.get(1)?;
    let (_, size_or_dir) = *parts.get(2)?;
    let name_start = parts.get(3)?.0;

    let mut date_parts = date.split('-');
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    let year: i32 = match date_parts.next()?.parse::<i32>().ok()? {
        year if year < 70 => 2000 + year,
        year if year < 100 => 1900 + year,
        year => year,
    };

    let upper = time.to_ascii_uppercase();
    let (clock, pm) = match upper.strip_suffix("PM") {
        Some(clock) => (clock, true),
        None => (upper.strip_suffix("AM").unwrap_or(&upper), false),
    };
    let (hour, minute) = clock.split_once(':')?;
    let mut hour: u32 = hour.parse().ok()?;
    if pm && hour < 12 {
        hour += 12;
    } else if !pm && hour == 12 && upper.ends_with("AM") {
        hour = 0;
    }
    let modified = utc_seconds(civil_date(year, month, day)?, hour, minute.parse().ok()?, 0);

    let mut entry = empty_entry(line[name_start..].to_string());
    if size_or_dir.eq_ignore_ascii_case("<DIR>") {
        entry.is_dir = true;
    } else {
        entry.size = size_or_dir.replace(',', "").parse().ok()?;
    }
    entry.modified = modified;
    Some(entry)
}
