use std::cmp;

#[cfg(feature = "seaorm")]
use sea_orm::{
    ConnectionTrait, EntityTrait, FromQueryResult, PaginatorTrait as _, Select,
    entity::prelude::async_trait::async_trait,
};
use serde::{Deserialize, Serialize};
use validator::Validate;

#[cfg(feature = "seaorm")]
use crate::Error;

/// Standard paginated response: total item count plus one page of data.
#[derive(Serialize, Debug)]
pub struct PageData<T> {
    /// Total number of items across all pages.
    pub total: u64,
    /// Items of the requested page.
    pub data: Vec<T>,
}

impl<T> PageData<T> {
    /// Build from a `(data, total)` tuple, e.g. as returned by
    /// `Condition::select_page` or [`PaginationParam::split`].
    pub fn new(data: (Vec<T>, u64)) -> Self {
        Self {
            total: data.1,
            data: data.0,
        }
    }
}

/// Pagination parameters (`page` / `size`) accepted from query or body.
///
/// Both fields fall back to defaults (page 1, size 10) when missing. Call
/// `validate` (from `validator`) to enforce `page >= 1` and
/// `1 <= size <= 100`; with axum, `Valid<Query<PaginationParam>>` (from
/// `axum-valid`) runs the same validation during extraction.
///
/// [`SelectPage::select_page`] additionally rejects `size == 0` and offsets
/// that would overflow `u64`, even when `validate` was not called.
#[derive(Deserialize, Validate, Clone, Debug)]
#[serde(default)]
pub struct PaginationParam {
    /// 1-based page index.
    #[validate(range(min = 1))]
    pub page: u64,

    /// Number of items per page, capped at 100 by validation.
    #[validate(range(min = 1, max = 100))]
    pub size: u64,
}

impl Default for PaginationParam {
    fn default() -> Self {
        Self { page: 1, size: 10 }
    }
}

impl PaginationParam {
    /// New pagination params using the defaults (page 1, size 10).
    pub fn new() -> Self {
        Self::default()
    }

    /// 0-based index of the first item of the page (saturating).
    pub fn left(&self) -> u64 {
        self.page.saturating_sub(1).saturating_mul(self.size)
    }

    /// Exclusive 0-based end index of the page (saturating).
    pub fn right(&self) -> u64 {
        self.page.saturating_mul(self.size)
    }

    /// Clamp a `u64` offset/count down to [`usize`] so it can be used for
    /// in-memory slicing on any platform.
    pub fn round(p: u64) -> usize {
        cmp::min(p, usize::MAX as u64) as usize
    }

    /// Apply the pagination to an in-memory list, returning the requested page
    /// plus the total item count.
    pub fn split<T>(&self, data: Vec<T>) -> PageData<T> {
        let cnt = data.len();
        PageData::new((
            data.into_iter()
                .skip(Self::round(self.left()))
                .take(Self::round(self.size))
                .collect(),
            cnt as u64,
        ))
    }
}

/// Extension for SeaORM `Select`: execute a query with optional pagination and
/// get back `(items, total_count)`.
#[cfg(feature = "seaorm")]
#[async_trait]
pub trait SelectPage<E, C>
where
    E: EntityTrait,
    C: ConnectionTrait,
{
    /// Fetch one page when `p` is given, or the whole result set (with its
    /// length as total) otherwise.
    ///
    /// Without `p` the entire result set is loaded into memory; request-facing
    /// callers should always attach a [`PaginationParam`] and enforce their own
    /// upper bound (for example HTTP query/body limits).
    ///
    /// `size == 0` and offsets that would overflow `u64` return an error
    /// instead of panicking or wrapping.
    ///
    /// # Errors
    /// Returns [`Error::PaginationSize`] when `size == 0`,
    /// [`Error::PaginationOverflow`] when the offset overflows `u64`, and
    /// [`Error::Db`] when the query fails.
    async fn select_page(
        self,
        db: &C,
        p: Option<PaginationParam>,
    ) -> crate::Result<(Vec<E::Model>, u64)>;
}

#[cfg(feature = "seaorm")]
#[async_trait]
impl<M, E, C> SelectPage<E, C> for Select<E>
where
    E: EntityTrait<Model = M>,
    M: FromQueryResult + Sized + Send + Sync,
    C: ConnectionTrait,
{
    async fn select_page(
        self,
        db: &C,
        p: Option<PaginationParam>,
    ) -> crate::Result<(Vec<E::Model>, u64)> {
        if let Some(page) = p {
            // SeaORM asserts `page_size != 0` and multiplies
            // `page_size * page_index` without checks; reject both here so
            // unvalidated request parameters cannot panic or wrap.
            if page.size == 0 {
                return Err(Error::PaginationSize);
            }
            let page_index = page.page.saturating_sub(1);
            if page_index.checked_mul(page.size).is_none() {
                return Err(Error::PaginationOverflow);
            }
            let q = self.paginate(db, page.size);
            Ok((q.fetch_page(page_index).await?, q.num_items().await?))
        } else {
            let res = self.all(db).await?;
            let cnt = res.len() as u64;
            Ok((res, cnt))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- normal path ----

    #[test]
    fn page_data_new() {
        let page = PageData::new((vec![1, 2, 3], 7));
        assert_eq!(page.total, 7);
        assert_eq!(page.data, vec![1, 2, 3]);
    }

    #[test]
    fn page_data_serialize() {
        let value = serde_json::to_value(PageData::new((vec!["a"], 1))).unwrap();
        assert_eq!(value, serde_json::json!({"total": 1, "data": ["a"]}));
    }

    #[test]
    fn normal_page_data_serialize_empty() {
        let s = serde_json::to_string(&PageData::new((Vec::<u8>::new(), 0))).unwrap();
        assert_eq!(s, r#"{"total":0,"data":[]}"#);
    }

    #[test]
    fn pagination_default() {
        let p = PaginationParam::default();
        assert_eq!((p.page, p.size), (1, 10));
        assert_eq!((p.left(), p.right()), (0, 10));

        let p = PaginationParam::new();
        assert_eq!((p.page, p.size), (1, 10));
    }

    #[test]
    fn pagination_deserialize() {
        let p: PaginationParam = serde_json::from_str(r#"{"page": 2, "size": 20}"#).unwrap();
        assert_eq!((p.page, p.size), (2, 20));
        // Missing fields fall back to defaults.
        let p: PaginationParam = serde_json::from_str("{}").unwrap();
        assert_eq!((p.page, p.size), (1, 10));
        // String numbers are rejected.
        assert!(serde_json::from_str::<PaginationParam>(r#"{"page": "2"}"#).is_err());
    }

    #[test]
    fn normal_pagination_deserialize_partial_fields() {
        let p: PaginationParam = serde_json::from_str(r#"{"page": 5}"#).unwrap();
        assert_eq!((p.page, p.size), (5, 10));
        let p: PaginationParam = serde_json::from_str(r#"{"size": 20}"#).unwrap();
        assert_eq!((p.page, p.size), (1, 20));
        // Unknown fields are ignored.
        let p: PaginationParam =
            serde_json::from_str(r#"{"page": 2, "size": 20, "extra": true}"#).unwrap();
        assert_eq!((p.page, p.size), (2, 20));
    }

    #[test]
    fn normal_pagination_validate_accepts_legal_range() {
        for (page, size) in [(1, 1), (5, 100), (u64::MAX, 100)] {
            assert!(
                PaginationParam { page, size }.validate().is_ok(),
                "page={page} size={size}"
            );
        }
    }

    #[test]
    fn pagination_validate() {
        // Deserialization alone does not reject out-of-range values.
        let p: PaginationParam = serde_json::from_str(r#"{"page": 0}"#).unwrap();
        assert!(p.validate().is_err());
        let p: PaginationParam = serde_json::from_str(r#"{"size": 101}"#).unwrap();
        assert!(p.validate().is_err());
        let p: PaginationParam = serde_json::from_str(r#"{"page": 5, "size": 100}"#).unwrap();
        assert!(p.validate().is_ok());
    }

    #[test]
    fn pagination_split() {
        let p = PaginationParam { page: 2, size: 3 };
        let page = p.split(vec![1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(page.total, 7);
        assert_eq!(page.data, vec![4, 5, 6]);
    }

    #[test]
    fn normal_pagination_split_pages() {
        let first = PaginationParam { page: 1, size: 3 }.split(vec![1, 2, 3, 4]);
        assert_eq!(first.data, vec![1, 2, 3]);
        let last = PaginationParam { page: 2, size: 3 }.split(vec![1, 2, 3, 4]);
        assert_eq!(last.data, vec![4]);
        let empty = PaginationParam::default().split(Vec::<i32>::new());
        assert_eq!(empty.total, 0);
        assert!(empty.data.is_empty());
    }

    // ---- boundary ----

    #[test]
    fn pagination_bounds_saturate() {
        // `page: 0` (only reachable without validation) must not underflow.
        let p = PaginationParam { page: 0, size: 10 };
        assert_eq!((p.left(), p.right()), (0, 0));

        // Huge values saturate instead of overflowing.
        let p = PaginationParam {
            page: u64::MAX,
            size: 100,
        };
        assert_eq!(p.left(), u64::MAX);
        assert_eq!(p.right(), u64::MAX);
        assert_eq!(PaginationParam::round(u64::MAX), usize::MAX);
        assert_eq!(PaginationParam::round(42), 42);

        // An out-of-range window yields an empty page instead of a panic.
        let page = p.split(vec![1, 2, 3]);
        assert_eq!(page.total, 3);
        assert!(page.data.is_empty());
    }

    #[test]
    fn boundary_pagination_validation_rejects_out_of_range() {
        for (page, size) in [(0, 10), (1, 0), (1, 101), (0, 0), (1, u64::MAX)] {
            assert!(
                PaginationParam { page, size }.validate().is_err(),
                "page={page} size={size}"
            );
        }
    }

    #[test]
    fn boundary_pagination_deserialize_rejects_bad_types() {
        for input in [
            r#"{"page": null}"#,
            r#"{"page": -1}"#,
            r#"{"page": 2.5}"#,
            r#"{"page": true}"#,
            r#"{"page": []}"#,
            r#"{"page": "2"}"#,
            r#"{"size": -1}"#,
        ] {
            assert!(
                serde_json::from_str::<PaginationParam>(input).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn boundary_pagination_unvalidated_values() {
        // Deserialization does not validate; page 0 / size 0 must not panic.
        let p = PaginationParam { page: 0, size: 10 };
        assert_eq!((p.left(), p.right()), (0, 0));

        let p = PaginationParam { page: 1, size: 0 };
        assert_eq!((p.left(), p.right()), (0, 0));
        let page = p.split(vec![1, 2, 3]);
        assert_eq!(page.total, 3);
        assert!(page.data.is_empty());

        let p = PaginationParam { page: 5, size: 2 };
        let page = p.split(vec![1, 2, 3]);
        assert_eq!(page.total, 3);
        assert!(page.data.is_empty());
    }

    // ---- extreme ----

    #[test]
    fn extreme_pagination_u64_max() {
        let input = format!(r#"{{"page": {}, "size": 100}}"#, u64::MAX);
        let p: PaginationParam = serde_json::from_str(&input).unwrap();
        assert!(p.validate().is_ok());
        let page = p.split(vec![1, 2, 3]);
        assert_eq!(page.total, 3);
        assert!(page.data.is_empty());
    }
}
