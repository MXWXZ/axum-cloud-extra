use std::collections::HashSet;
use std::hash::Hash;

#[cfg(feature = "seaorm")]
use sea_orm::prelude::DateTimeUtc;
use serde::Deserialize;
use validator::{Validate, ValidationError};

use crate::HyUuid;

/// `validator` helper checking that a list contains no duplicate items.
///
/// The list length is not capped; callers must enforce a maximum at the
/// request-body/transport layer.
///
/// # Errors
/// Will return `Err` when `x` has duplicate items.
pub fn unique_validator<T: Eq + Hash>(x: &[T]) -> Result<(), ValidationError> {
    let mut seen = HashSet::with_capacity(x.len());
    if x.iter().all(|i| seen.insert(i)) {
        Ok(())
    } else {
        Err(ValidationError::new("not unique"))
    }
}

/// Request payload carrying a list of unique IDs.
///
/// The list length is not capped and duplicates are only rejected when
/// `Validate::validate` is called (or by `axum-valid`'s
/// `Valid<Json<IDsReq>>`). Enforce a maximum list size at the request-body
/// layer and always validate before processing.
#[derive(Debug, Validate, Deserialize)]
pub struct IDsReq {
    /// Entity IDs, must not contain duplicates.
    #[validate(custom(function = "unique_validator"))]
    pub id: Vec<HyUuid>,
}

/// Request payload carrying an optional list of unique IDs.
///
/// The list length is not capped and duplicates are only rejected when
/// `Validate::validate` is called (or by `axum-valid`'s
/// `Valid<Json<OptionIDsReq>>`). Enforce a maximum list size at the
/// request-body layer and always validate before processing.
#[derive(Debug, Validate, Deserialize)]
pub struct OptionIDsReq {
    /// Entity IDs, must not contain duplicates.
    #[validate(custom(function = "unique_validator"))]
    pub id: Option<Vec<HyUuid>>,
}

/// Created/updated time range filters, consumed by
/// `Condition::add_time`.
///
/// All values are UTC datetimes, the same type the `entity_timestamp`
/// macro stores, and deserialize from RFC 3339 *strings* like
/// `2024-01-01T00:00:00Z` (a timezone offset is required; non-UTC offsets
/// are converted to UTC).
#[cfg(feature = "seaorm")]
#[derive(Debug, Deserialize, Validate)]
pub struct TimeParam {
    /// `created_at >= created_start` filter.
    pub created_start: Option<DateTimeUtc>,
    /// `created_at <= created_end` filter.
    pub created_end: Option<DateTimeUtc>,

    /// `updated_at >= updated_start` filter.
    pub updated_start: Option<DateTimeUtc>,
    /// `updated_at <= updated_end` filter.
    pub updated_end: Option<DateTimeUtc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- normal path ----

    #[test]
    fn unique_validator_works() {
        assert!(unique_validator(&Vec::<u8>::new()).is_ok());
        assert!(unique_validator(&[1, 2, 3]).is_ok());
        assert!(unique_validator(&[1, 2, 2]).is_err());
    }

    #[test]
    fn normal_unique_validator_distinct() {
        assert!(unique_validator(&[1]).is_ok());
        assert!(unique_validator(&["a", "b", "c"]).is_ok());
    }

    #[test]
    fn ids_req_validate() {
        let a = HyUuid::new();
        let b = HyUuid::new();

        let req: IDsReq =
            serde_json::from_value(serde_json::json!({ "id": [a.to_string(), b.to_string()] }))
                .unwrap();
        assert!(req.validate().is_ok());

        // Duplicates pass deserialization but fail validation.
        let req: IDsReq =
            serde_json::from_value(serde_json::json!({ "id": [a.to_string(), a.to_string()] }))
                .unwrap();
        assert!(req.validate().is_err());
    }

    #[test]
    fn option_ids_req_validate() {
        let a = HyUuid::new();

        // Missing or null ids skip validation.
        let req: OptionIDsReq = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(req.id.is_none());
        assert!(req.validate().is_ok());
        let req: OptionIDsReq = serde_json::from_value(serde_json::json!({ "id": null })).unwrap();
        assert!(req.validate().is_ok());

        let req: OptionIDsReq =
            serde_json::from_value(serde_json::json!({ "id": [a.to_string()] })).unwrap();
        assert!(req.validate().is_ok());
        let req: OptionIDsReq =
            serde_json::from_value(serde_json::json!({ "id": [a.to_string(), a.to_string()] }))
                .unwrap();
        assert!(req.validate().is_err());
    }

    #[test]
    fn normal_ids_req_empty_list() {
        let req: IDsReq = serde_json::from_value(serde_json::json!({"id": []})).unwrap();
        assert!(req.id.is_empty());
        assert!(req.validate().is_ok());
    }

    #[test]
    fn normal_ids_req_accepts_nil() {
        let nil = HyUuid::nil();
        let req: IDsReq =
            serde_json::from_value(serde_json::json!({"id": [nil.to_string()]})).unwrap();
        assert_eq!(req.id, vec![nil]);
        assert!(req.validate().is_ok());
    }

    #[test]
    fn normal_option_ids_empty_and_missing() {
        let req: OptionIDsReq = serde_json::from_value(serde_json::json!({"id": []})).unwrap();
        assert_eq!(req.id, Some(Vec::new()));
        assert!(req.validate().is_ok());
    }

    // ---- boundary ----

    #[test]
    fn boundary_unique_validator_duplicates_and_error() {
        let err = unique_validator(&[1, 2, 1]).unwrap_err();
        assert_eq!(err.code.as_ref(), "not unique");
        assert!(unique_validator(&["a", "a"]).is_err());
    }

    #[test]
    fn boundary_ids_req_invalid() {
        assert!(serde_json::from_value::<IDsReq>(serde_json::json!({})).is_err());
        assert!(serde_json::from_value::<IDsReq>(serde_json::json!({"id": null})).is_err());
        assert!(serde_json::from_value::<IDsReq>(serde_json::json!({"id": "x"})).is_err());
        assert!(serde_json::from_value::<IDsReq>(serde_json::json!({"id": [1]})).is_err());
        for bad in [
            "not-a-uuid",
            "550e8400e29b41d4a716446655440000",
            "{550e8400-e29b-41d4-a716-446655440000}",
            "urn:uuid:550e8400-e29b-41d4-a716-446655440000",
        ] {
            let v = serde_json::json!({"id": [bad]});
            assert!(serde_json::from_value::<IDsReq>(v).is_err(), "{bad}");
        }

        let a = HyUuid::new();
        let req: IDsReq =
            serde_json::from_value(serde_json::json!({"id": [a.to_string(), a.to_string()]}))
                .unwrap();
        assert!(req.validate().is_err());
    }

    #[test]
    fn boundary_option_ids_invalid() {
        assert!(serde_json::from_value::<OptionIDsReq>(serde_json::json!({"id": "x"})).is_err());
        let a = HyUuid::new();
        let req: OptionIDsReq =
            serde_json::from_value(serde_json::json!({"id": [a.to_string(), a.to_string()]}))
                .unwrap();
        assert!(req.validate().is_err());
    }

    // ---- TimeParam (seaorm) ----

    #[cfg(feature = "seaorm")]
    mod time_param_tests {
        use super::*;

        fn ts(s: &str) -> DateTimeUtc {
            s.parse().unwrap()
        }

        #[test]
        fn normal_time_param_offsets_and_empty() {
            let p: TimeParam = serde_json::from_str("{}").unwrap();
            assert!(p.created_start.is_none());
            assert!(p.created_end.is_none());
            assert!(p.updated_start.is_none());
            assert!(p.updated_end.is_none());
            assert!(p.validate().is_ok());

            let p: TimeParam = serde_json::from_str(
                r#"{"created_start":"2024-01-01T12:00:00+08:00","updated_end":"2024-01-01T00:00:00Z"}"#,
            )
            .unwrap();
            assert_eq!(p.created_start.unwrap(), ts("2024-01-01T04:00:00Z"));
            assert_eq!(p.updated_end.unwrap(), ts("2024-01-01T00:00:00Z"));
        }

        #[test]
        fn boundary_time_param_rejects_naive_and_invalid_values() {
            for input in [
                r#"{"created_start":"2024-01-01T00:00:00"}"#,
                r#"{"created_start":"2024-01-01"}"#,
                r#"{"created_start":"2024-02-30T00:00:00Z"}"#,
                r#"{"created_start":"2024-01-01T25:00:00Z"}"#,
                r#"{"created_start":"2024-13-01T00:00:00Z"}"#,
                r#"{"created_start":"2024-01-01T00:00:00Z junk"}"#,
                r#"{"created_start":123}"#,
                r#"{"created_start":true}"#,
            ] {
                assert!(serde_json::from_str::<TimeParam>(input).is_err(), "{input}");
            }
        }

        #[test]
        fn boundary_time_param_separator_and_precision() {
            // RFC 3339 allows a space separator; chrono also accepts lowercase z.
            let p: TimeParam =
                serde_json::from_str(r#"{"created_start":"2024-01-01 12:00:00Z"}"#).unwrap();
            assert!(p.created_start.is_some());
            let p: TimeParam =
                serde_json::from_str(r#"{"created_start":"2024-01-01T12:00:00z"}"#).unwrap();
            assert!(p.created_start.is_some());
            // More than nanosecond precision is accepted (truncated by chrono).
            let p: TimeParam =
                serde_json::from_str(r#"{"created_start":"2024-01-01T00:00:00.123456789123Z"}"#)
                    .unwrap();
            assert!(p.created_start.is_some());
        }

        #[test]
        fn extreme_time_param_offset_rollover_and_leap_second() {
            // +08:00 midnight rolls back to the previous UTC day.
            let p: TimeParam =
                serde_json::from_str(r#"{"created_start":"2024-01-01T00:00:00+08:00"}"#).unwrap();
            assert_eq!(p.created_start.unwrap(), ts("2023-12-31T16:00:00Z"));

            // Leap-second input is accepted (chrono normalizes it internally).
            let p: TimeParam =
                serde_json::from_str(r#"{"created_start":"2016-12-31T23:59:60Z"}"#).unwrap();
            assert!(p.created_start.is_some());
        }
    }
}
