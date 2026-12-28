//! REST API helpers: pagination parameters, dynamic query condition building
//! and common request payloads.
//!
//! # Extracting request payloads with axum
//!
//! With the `axum` feature (enabled by `api`), `axum` and `axum_valid` are
//! re-exported from the crate root. The payloads in this module derive
//! [`validator::Validate`], so they can be extracted and validated in one step
//! by wrapping an axum extractor with `axum_valid::Valid`:
//!
//! ```
//! use axum_cloud_extra::api::PaginationParam;
//! use axum_cloud_extra::axum::extract::Query;
//! use axum_cloud_extra::axum_valid::Valid;
//!
//! async fn list(Valid(Query(page)): Valid<Query<PaginationParam>>) -> String {
//!     // `page >= 1` and `1 <= size <= 100` are guaranteed here.
//!     format!("page={} size={}", page.page, page.size)
//! }
//! ```
//!
//! Validation failures become `400 Bad Request` with a plain-text body
//! (enable `axum-valid`'s `422` feature to get `422 Unprocessable Entity`
//! instead); malformed JSON or query strings are rejected by the inner axum
//! extractor as usual. When validation is not needed, plain axum extractors
//! (`Query<PaginationParam>`, `Json<IDsReq>`, `Path<HyUuid>`) work as-is.
//!
//! [`QsQuery`] is a `serde_qs`-backed replacement for axum's `Query` when
//! clients send repeated `key[]` or nested bracket keys (`?tag[]=a&tag[]=b`,
//! also accepted percent-encoded as `tag%5B%5D=...`). It follows the same
//! model: extraction only deserializes, and `Valid<QsQuery<T>>` validates.
//! Malformed query strings fail with [`Error::QsQuery`](crate::Error::QsQuery)
//! (`400 Bad Request`, plain text).

#[cfg(feature = "seaorm")]
mod condition;
mod pagination;
mod qs;
mod request;

#[cfg(feature = "seaorm")]
pub use condition::{Condition, IntoExpr};
#[cfg(feature = "seaorm")]
pub use pagination::SelectPage;
pub use pagination::{PageData, PaginationParam};
pub use qs::QsQuery;
#[cfg(feature = "seaorm")]
pub use request::TimeParam;
pub use request::{IDsReq, OptionIDsReq, unique_validator};
