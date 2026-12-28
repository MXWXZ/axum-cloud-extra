//! [`QsQuery`]: `serde_qs`-backed query extractor for repeated and nested keys.

use axum::{
    extract::FromRequestParts,
    http::{Uri, request::Parts},
};
use axum_valid::HasValidate;
use serde::de::DeserializeOwned;
use serde_qs::{Config as QsConfig, DuplicateKeyBehavior};

use crate::Error;

/// Maximum bracket-nesting depth accepted in query keys.
const MAX_DEPTH: usize = 5;

/// Query decoding rules shared by the extractor and [`QsQuery::try_from_uri`].
const CONFIG: QsConfig = QsConfig::new()
    .max_depth(MAX_DEPTH)
    .use_form_encoding(true)
    .duplicate_key_behavior(DuplicateKeyBehavior::Error);

/// Query-string extractor for repeated (`key[]=a&key[]=b`) and nested
/// (`filter[name]=x`) parameters.
///
/// axum's `Query` deserializes flat `key=value` pairs only. This extractor
/// parses the query string with `serde_qs` instead, so sequence fields accept
/// repeated `key[]` keys (raw or percent-encoded as `key%5B%5D`) and bracket
/// keys build nested structs or maps. Extraction only deserializes, like the
/// other axum extractors; wrap it in `Valid` to run [`validator::Validate`]:
///
/// ```
/// use axum_cloud_extra::api::{QsQuery, unique_validator};
/// use axum_cloud_extra::axum_valid::Valid;
/// use serde::Deserialize;
/// use validator::Validate;
///
/// #[derive(Deserialize, Validate)]
/// struct Filter {
///     #[validate(custom(function = "unique_validator"))]
///     tag: Vec<String>,
/// }
///
/// async fn list(Valid(QsQuery(filter)): Valid<QsQuery<Filter>>) -> String {
///     // `?tag[]=a&tag[]=b` (or `tag%5B%5D=...`) reaches the handler only when
///     // `filter.tag` has no duplicates.
///     format!("{:?}", filter.tag)
/// }
/// ```
///
/// Keys are decoded as `application/x-www-form-urlencoded` (`+` is a space and
/// `%5B`/`%5D` are brackets). Nesting is capped at 5 bracket levels (deeper
/// keys are kept as literal keys), and repeated scalar parameters such as
/// `page=1&page=2` are rejected. Repeated `key[]` values are not length-capped,
/// so bound list lengths with `#[validate(length(max = ...))]` or a custom
/// validator.
///
/// Deserialization failures become [`Error::QsQuery`] (`400 Bad Request`, plain
/// text); validation failures are turned into responses by `Valid`.
#[derive(Debug, Clone, Copy, Default)]
pub struct QsQuery<T>(pub T);

impl<T> QsQuery<T> {
    /// Consume the extractor and return the inner value.
    pub fn into_inner(self) -> T {
        self.0
    }

    /// Deserialize the query part of `uri` using the extractor's rules.
    ///
    /// # Errors
    /// Returns [`Error::QsQuery`] when the query string cannot be parsed or
    /// deserialized into `T`.
    pub fn try_from_uri(uri: &Uri) -> crate::Result<Self>
    where
        T: DeserializeOwned,
    {
        let query = uri.query().unwrap_or_default();
        Ok(Self(CONFIG.deserialize_str::<T>(query)?))
    }
}

impl<S, T> FromRequestParts<S> for QsQuery<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Self::try_from_uri(&parts.uri)
    }
}

impl<T> HasValidate for QsQuery<T> {
    type Validate = T;

    fn get_validate(&self) -> &Self::Validate {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde::Deserialize;

    use super::*;

    fn parse<T: DeserializeOwned>(query: &str) -> crate::Result<T> {
        let uri: Uri = format!("http://localhost/?{query}").parse().unwrap();
        QsQuery::<T>::try_from_uri(&uri).map(QsQuery::into_inner)
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Filter {
        tag: Option<Vec<String>>,
        name: Option<String>,
        page: Option<u32>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Nested {
        filter: Inner,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Inner {
        name: String,
        ids: Vec<u32>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct DepthRoot {
        a: Depth1,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Depth1 {
        b: Depth2,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Depth2 {
        c: Depth3,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Depth3 {
        d: Depth4,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Depth4 {
        e: HashMap<String, String>,
    }

    // ---- normal path ----

    #[test]
    fn normal_repeated_brackets() {
        for query in [
            "tag[]=a&tag[]=b&name=foo&page=2",
            "tag%5B%5D=a&tag%5B%5D=b&name=foo&page=2",
        ] {
            let f: Filter = parse(query).unwrap();
            assert_eq!(
                f,
                Filter {
                    tag: Some(vec!["a".to_owned(), "b".to_owned()]),
                    name: Some("foo".to_owned()),
                    page: Some(2),
                },
                "{query}"
            );
        }
    }

    #[test]
    fn normal_nested_and_indexed_keys() {
        let n: Nested = parse("filter[name]=x&filter[ids][]=1&filter[ids][]=2").unwrap();
        assert_eq!(
            n,
            Nested {
                filter: Inner {
                    name: "x".to_owned(),
                    ids: vec![1, 2],
                },
            }
        );

        let n: Nested = parse("filter[name]=x&filter[ids][0]=1&filter[ids][1]=2").unwrap();
        assert_eq!(n.filter.ids, vec![1, 2]);
    }

    #[test]
    fn normal_empty_query_and_value_decoding() {
        let f: Filter = parse("").unwrap();
        assert_eq!(
            f,
            Filter {
                tag: None,
                name: None,
                page: None,
            }
        );

        // No query component at all is treated like an empty one.
        let uri: Uri = "http://localhost/".parse().unwrap();
        let q = QsQuery::<Filter>::try_from_uri(&uri).unwrap();
        assert_eq!(q.into_inner().page, None);

        // Form decoding applies to values as well: `+`/`%20` are spaces and
        // `%5B`/`%5D` are brackets.
        let f: Filter = parse("name=a+b%20c&tag%5B%5D=%5Bx%5D").unwrap();
        assert_eq!(f.name.as_deref(), Some("a b c"));
        assert_eq!(f.tag, Some(vec!["[x]".to_owned()]));
    }

    // ---- boundary ----

    #[test]
    fn boundary_duplicate_scalar_rejected() {
        for query in ["page=1&page=2", "name=a&name=b"] {
            assert!(
                matches!(parse::<Filter>(query), Err(Error::QsQuery(_))),
                "{query} should be rejected"
            );
        }

        // Repeated list values are not duplicates of a scalar.
        let f: Filter = parse("tag[]=a&tag[]=a").unwrap();
        assert_eq!(f.tag, Some(vec!["a".to_owned(), "a".to_owned()]));
    }

    #[test]
    fn boundary_invalid_value_and_mixed_shapes() {
        for query in ["page=abc", "tag[]=a&tag[0]=b"] {
            assert!(
                matches!(parse::<Filter>(query), Err(Error::QsQuery(_))),
                "{query} should be rejected"
            );
        }
    }

    #[test]
    fn boundary_max_depth_caps_nesting() {
        // Five bracket levels are nested as usual.
        let root: DepthRoot = parse("a[b][c][d][e][f]=1").unwrap();
        assert_eq!(root.a.b.c.d.e.get("f").map(String::as_str), Some("1"));

        // A sixth level is kept as a literal key instead of nesting deeper.
        assert!(matches!(
            parse::<DepthRoot>("a[b][c][d][e][f][g]=1"),
            Err(Error::QsQuery(_))
        ));
    }

    // ---- extreme ----

    #[test]
    fn extreme_deep_nesting_does_not_panic() {
        #[derive(Debug, Deserialize)]
        struct Single {
            #[allow(dead_code)]
            a: String,
        }

        let query = format!("a{}=1", "[b]".repeat(10_000));
        assert!(matches!(parse::<Single>(&query), Err(Error::QsQuery(_))));
    }

    #[test]
    fn extreme_many_repeated_values() {
        let query = (0..1_000)
            .map(|i| format!("tag[]={i}"))
            .collect::<Vec<_>>()
            .join("&");
        let f: Filter = parse(&query).unwrap();
        assert_eq!(f.tag.unwrap().len(), 1_000);
    }
}
