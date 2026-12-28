//! Crate-wide error type and [`Result`] alias.
//!
//! ```
//! use axum_cloud_extra::{Error, Result};
//!
//! fn parse(s: &str) -> Result<()> {
//!     axum_cloud_extra::HyUuid::parse(s)?;
//!     Ok(())
//! }
//!
//! assert!(matches!(parse("bad"), Err(Error::UuidLength)));
//! ```

/// Errors returned by fallible APIs in this crate.
///
/// The enum is `#[non_exhaustive]`: match the variants you handle and add a
/// wildcard arm. It implements [`std::error::Error`] and is `Send + Sync`, so
/// it works with axum-cloud's `ResponseError` and with `?` in downstream
/// handlers (including those still returning `anyhow::Result`).
///
/// # HTTP responses (`axum` feature)
///
/// With the `axum` feature, `Error` implements
/// [`axum::response::IntoResponse`], so a handler can return
/// `axum_cloud_extra::Result<T>` directly:
///
/// | Variant | Status | Body |
/// | --- | --- | --- |
/// | `UuidLength` / `UuidVersion` / `Uuid` | `400 Bad Request` | error message (plain text) |
/// | `PaginationSize` / `PaginationOverflow` (`seaorm` feature) | `400 Bad Request` | error message (plain text) |
/// | `QsQuery` (`api` feature) | `400 Bad Request` | error message (plain text) |
/// | `Db` (`seaorm` feature) | `500 Internal Server Error` | empty (opaque) |
///
/// The `400` variants are caused by invalid request input, so their message is
/// safe to show to the client. Database errors are deliberately opaque
/// (the same policy as axum-cloud's `ResponseError`); inspect or log
/// `Display` / [`source`](std::error::Error::source) on the server side if you
/// need the details.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// UUID string is not exactly 36 bytes.
    #[error("uuid error: uuid must be 36 bytes")]
    UuidLength,
    /// UUID is valid but not version 4 (the nil UUID is allowed).
    #[error("uuid error: only uuid v4 is allowed")]
    UuidVersion,
    /// UUID parsing failed; [`Display`](std::fmt::Display) and
    /// [`source`](std::error::Error::source) delegate to [`uuid::Error`].
    #[error("{0}")]
    Uuid(#[from] uuid::Error),
    /// SeaORM database error; [`Display`](std::fmt::Display) and
    /// [`source`](std::error::Error::source) delegate to [`sea_orm::DbErr`].
    #[cfg(feature = "seaorm")]
    #[error("{0}")]
    Db(#[from] sea_orm::DbErr),
    /// Pagination `size` is zero.
    #[cfg(feature = "seaorm")]
    #[error("pagination size must be at least 1")]
    PaginationSize,
    /// Pagination offset overflows `u64`.
    #[cfg(feature = "seaorm")]
    #[error("pagination offset overflows u64")]
    PaginationOverflow,
    /// Query string parsing failed; [`Display`](std::fmt::Display) and
    /// [`source`](std::error::Error::source) delegate to [`serde_qs::Error`].
    #[cfg(feature = "api")]
    #[error("{0}")]
    QsQuery(#[from] serde_qs::Error),
}

/// [`std::result::Result`] alias defaulting to [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(feature = "axum")]
impl axum::response::IntoResponse for Error {
    fn into_response(self) -> axum::response::Response {
        use axum::http::StatusCode;

        let status = match &self {
            Error::UuidLength | Error::UuidVersion | Error::Uuid(_) => StatusCode::BAD_REQUEST,
            #[cfg(feature = "seaorm")]
            Error::PaginationSize | Error::PaginationOverflow => StatusCode::BAD_REQUEST,
            #[cfg(feature = "api")]
            Error::QsQuery(_) => StatusCode::BAD_REQUEST,
            #[cfg(feature = "seaorm")]
            Error::Db(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
        (status, self.to_string()).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- normal path ----

    #[test]
    fn display_messages_are_stable() {
        assert_eq!(
            Error::UuidLength.to_string(),
            "uuid error: uuid must be 36 bytes"
        );
        assert_eq!(
            Error::UuidVersion.to_string(),
            "uuid error: only uuid v4 is allowed"
        );
        #[cfg(feature = "seaorm")]
        {
            assert_eq!(
                Error::PaginationSize.to_string(),
                "pagination size must be at least 1"
            );
            assert_eq!(
                Error::PaginationOverflow.to_string(),
                "pagination offset overflows u64"
            );
        }
    }

    #[test]
    fn uuid_source_is_exposed() {
        let inner = uuid::Uuid::parse_str("not-a-uuid").unwrap_err();
        let msg = inner.to_string();
        let err = Error::from(inner);

        assert!(matches!(err, Error::Uuid(_)));
        assert_eq!(err.to_string(), msg);
        assert!(std::error::Error::source(&err).is_some());
    }

    #[cfg(feature = "api")]
    #[test]
    fn qs_query_display_and_source_delegate() {
        let inner = serde_qs::Error::parse_err("bad query", 3);
        let expected = inner.to_string();
        let err = Error::QsQuery(inner);
        assert_eq!(err.to_string(), expected);

        let inner = serde_qs::Error::ParseInt("x".parse::<u32>().unwrap_err());
        let err = Error::QsQuery(inner);
        assert!(std::error::Error::source(&err).is_some());
    }

    #[cfg(feature = "seaorm")]
    #[test]
    fn db_source_is_exposed() {
        let inner = sea_orm::DbErr::Custom("boom".to_owned());
        let msg = inner.to_string();
        let err = Error::from(inner);

        assert!(matches!(err, Error::Db(_)));
        assert_eq!(err.to_string(), msg);
        assert!(std::error::Error::source(&err).is_some());
    }

    // ---- boundary ----

    #[test]
    fn error_is_send_sync_and_boxable() {
        fn assert_error<T: std::error::Error + Send + Sync + 'static>() {}
        fn assert_boxable<T: Into<Box<dyn std::error::Error + Send + Sync>>>() {}

        assert_error::<Error>();
        assert_boxable::<Error>();
    }

    // ---- axum ----

    #[cfg(feature = "axum")]
    mod axum_tests {
        use axum::http::StatusCode;
        use axum::response::IntoResponse;
        use futures::executor::block_on;
        use http_body_util::BodyExt;

        use super::*;

        fn body(res: axum::response::Response) -> String {
            let bytes = block_on(res.into_body().collect()).unwrap().to_bytes();
            String::from_utf8(bytes.to_vec()).unwrap()
        }

        #[test]
        fn uuid_errors_are_bad_request_with_message() {
            for (err, expected) in [
                (Error::UuidLength, "uuid error: uuid must be 36 bytes"),
                (Error::UuidVersion, "uuid error: only uuid v4 is allowed"),
            ] {
                let res = err.into_response();
                assert_eq!(res.status(), StatusCode::BAD_REQUEST);
                assert_eq!(body(res), expected);
            }

            let inner = uuid::Uuid::parse_str("not-a-uuid").unwrap_err();
            let expected = inner.to_string();
            let res = Error::from(inner).into_response();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
            assert!(body(res).contains(&expected));
        }

        #[cfg(feature = "seaorm")]
        #[test]
        fn pagination_errors_are_bad_request_with_message() {
            for (err, expected) in [
                (Error::PaginationSize, "pagination size must be at least 1"),
                (Error::PaginationOverflow, "pagination offset overflows u64"),
            ] {
                let res = err.into_response();
                assert_eq!(res.status(), StatusCode::BAD_REQUEST);
                assert_eq!(body(res), expected);
            }
        }

        #[cfg(feature = "api")]
        #[test]
        fn qs_query_error_is_bad_request_with_message() {
            let err = Error::QsQuery(serde_qs::Error::parse_err("bad query", 3));
            let expected = err.to_string();
            let res = err.into_response();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
            assert!(body(res).contains(&expected));
        }

        #[cfg(feature = "seaorm")]
        #[test]
        fn db_error_is_opaque_internal_server_error() {
            let err = Error::Db(sea_orm::DbErr::Custom("secret detail".to_owned()));
            let res = err.into_response();
            assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert!(body(res).is_empty());
        }
    }
}
