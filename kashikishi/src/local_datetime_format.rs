use jiff::{ZonedDateTime, civil::DateTime, tz::TimeZone};
use serde::{Deserialize, Deserializer, Serializer};

const FORMAT: &str = "%Y-%m-%d %H:%M:%S";

pub fn serialize<S>(date: &ZonedDateTime, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.collect_str(&date.strftime(FORMAT))
}

pub fn deserialize<'de, D>(deserializer: D) -> Result<ZonedDateTime, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    let datetime = DateTime::strptime(FORMAT, &s).map_err(serde::de::Error::custom)?;
    TimeZone::system()
        .to_ambiguous_zoned_datetime(datetime)
        .unambiguous()
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use crate::categorized_memos::Memo;

    #[test]
    fn preserves_legacy_local_datetime_in_json() {
        let json = r#"{"created_at":"2026-01-15 12:34:56","title":null,"text":"memo"}"#;
        let memo: Memo = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&memo).unwrap(), json);
    }
}
