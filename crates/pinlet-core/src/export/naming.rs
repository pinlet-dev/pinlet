use crate::{config::ImageFormat, error::ExportError};

const SECONDS_PER_DAY: i64 = 86_400;
const DAYS_PER_400_YEARS: i64 = 146_097;
const DAYS_AT_UNIX_EPOCH: i64 = days_before_year(1970);

/// Caller-supplied Gregorian date and time. A Unix timestamp converts in UTC.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CivilTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl CivilTime {
    /// Converts Unix seconds, including pre-epoch dates, to a four-digit UTC year.
    pub fn from_unix_seconds(seconds: i64) -> Result<Self, ExportError> {
        let mut days = seconds.div_euclid(SECONDS_PER_DAY) + DAYS_AT_UNIX_EPOCH;
        if !(0..days_before_year(10_000)).contains(&days) {
            return Err(ExportError::UnixTimeOutOfRange { seconds });
        }

        // Skip whole Gregorian cycles before walking the remaining years.
        let mut year = (days / DAYS_PER_400_YEARS * 400 + 1) as u16;
        days %= DAYS_PER_400_YEARS;
        loop {
            let year_length = if is_leap_year(year) { 366 } else { 365 };
            if days < year_length {
                break;
            }
            days -= year_length;
            year += 1;
        }

        let mut month = 1;
        for length in month_lengths(year) {
            if days < i64::from(length) {
                break;
            }
            days -= i64::from(length);
            month += 1;
        }
        let time = seconds.rem_euclid(SECONDS_PER_DAY);
        Ok(Self {
            year,
            month,
            day: (days + 1) as u8,
            hour: (time / 3600) as u8,
            minute: (time / 60 % 60) as u8,
            second: (time % 60) as u8,
        })
    }
}

pub fn file_name(time: CivilTime, format: ImageFormat) -> Result<String, ExportError> {
    let CivilTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    } = time;
    let month_length = month
        .checked_sub(1)
        .and_then(|index| month_lengths(year).get(usize::from(index)).copied())
        .unwrap_or(0);
    if !(1..=9999).contains(&year)
        || !(1..=month_length).contains(&day)
        || hour >= 24
        || minute >= 60
        || second >= 60
    {
        return Err(ExportError::InvalidCivilTime);
    }

    let extension = match format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
    };
    Ok(format!(
        "Pinlet {year:04}-{month:02}-{day:02} {hour:02}-{minute:02}-{second:02}.{extension}"
    ))
}

pub fn file_name_from_unix_seconds(
    seconds: i64,
    format: ImageFormat,
) -> Result<String, ExportError> {
    file_name(CivilTime::from_unix_seconds(seconds)?, format)
}

const fn days_before_year(year: u16) -> i64 {
    let previous = year as i64 - 1;
    365 * previous + previous / 4 - previous / 100 + previous / 400
}

fn is_leap_year(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn month_lengths(year: u16) -> [u8; 12] {
    let february = if is_leap_year(year) { 29 } else { 28 };
    [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_civil_time_and_both_extensions() {
        let time = CivilTime {
            year: 2000,
            month: 2,
            day: 29,
            hour: 13,
            minute: 7,
            second: 3,
        };
        assert_eq!(
            file_name(time, ImageFormat::Png).unwrap(),
            "Pinlet 2000-02-29 13-07-03.png"
        );
        assert_eq!(
            file_name(time, ImageFormat::Jpeg).unwrap(),
            "Pinlet 2000-02-29 13-07-03.jpg"
        );
    }

    #[test]
    fn converts_epoch_seconds_on_both_sides_of_1970() {
        for (seconds, expected) in [
            (0, "Pinlet 1970-01-01 00-00-00.png"),
            (-1, "Pinlet 1969-12-31 23-59-59.png"),
            (951_782_400, "Pinlet 2000-02-29 00-00-00.png"),
            (-2_203_891_200, "Pinlet 1900-03-01 00-00-00.png"),
            (-62_135_596_800, "Pinlet 0001-01-01 00-00-00.png"),
            (253_402_300_799, "Pinlet 9999-12-31 23-59-59.png"),
        ] {
            assert_eq!(
                file_name_from_unix_seconds(seconds, ImageFormat::Png).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn invalid_civil_times_and_unrepresentable_timestamps_are_errors() {
        let time = CivilTime {
            year: 2000,
            month: 2,
            day: 29,
            hour: 0,
            minute: 0,
            second: 0,
        };
        for value in [
            CivilTime { year: 1900, ..time },
            CivilTime { year: 0, ..time },
            CivilTime { month: 13, ..time },
            CivilTime { day: 0, ..time },
            CivilTime { hour: 24, ..time },
            CivilTime { minute: 60, ..time },
            CivilTime { second: 60, ..time },
        ] {
            assert!(matches!(
                file_name(value, ImageFormat::Png),
                Err(ExportError::InvalidCivilTime)
            ));
        }
        for seconds in [i64::MIN, -62_135_596_801, 253_402_300_800, i64::MAX] {
            assert!(matches!(
                CivilTime::from_unix_seconds(seconds),
                Err(ExportError::UnixTimeOutOfRange { .. })
            ));
        }
    }
}
