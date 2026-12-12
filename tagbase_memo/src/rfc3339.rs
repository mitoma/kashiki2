use jiff::{ZonedDateTime, fmt::temporal::Pieces, tz::Offset};
use serde::{Deserialize, Deserializer, Serializer, de::Error as _};

pub(super) fn format(datetime: &ZonedDateTime, use_z: bool) -> String {
    let timestamp = datetime.timestamp();
    let offset = datetime.offset();
    let nanos = timestamp.subsec_nanosecond().unsigned_abs();
    // 既存の表記に合わせて、秒の小数部は 0・3・6・9 桁で書く。
    let digits = match nanos {
        0 => 0,
        n if n.is_multiple_of(1_000_000) => 3,
        n if n.is_multiple_of(1_000) => 6,
        _ => 9,
    };
    if use_z && offset == Offset::UTC {
        format!("{timestamp:.digits$}")
    } else {
        format!("{:.digits$}", timestamp.display_with_offset(offset))
    }
}

pub(super) fn serialize<S>(datetime: &ZonedDateTime, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_str(&format(datetime, true))
}

pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<ZonedDateTime, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    let pieces = Pieces::parse(&value).map_err(D::Error::custom)?;
    let (Some(time), Some(offset)) = (pieces.time(), pieces.to_numeric_offset()) else {
        return Err(D::Error::custom(
            "expected a date and time with a UTC offset",
        ));
    };
    if pieces.time_zone_annotation().is_some() {
        return Err(D::Error::custom(
            "unexpected time zone annotation in RFC 3339 datetime",
        ));
    }
    pieces
        .date()
        .to_datetime(time)
        .to_zoned_datetime(offset.to_time_zone())
        .map_err(D::Error::custom)
}
