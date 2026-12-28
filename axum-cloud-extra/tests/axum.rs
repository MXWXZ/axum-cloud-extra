#![cfg(all(feature = "api", feature = "axum", feature = "seaorm"))]

//! Axum integration tests: `Error` responses, validated extractors and
//! handler return types.

use axum_cloud_extra::{
    Error, HyUuid,
    api::{IDsReq, PageData, PaginationParam, QsQuery, unique_validator},
    axum::{
        Json, Router,
        body::Body,
        extract::{Path, Query},
        http::{Request, StatusCode},
        routing::{get, post},
    },
    axum_valid::Valid,
};
use futures::executor::block_on;
use http_body_util::BodyExt;
use sea_orm::DbErr;
use serde::Deserialize;
use tower::ServiceExt;
use validator::Validate;

const ID: &str = "550e8400-e29b-41d4-a716-446655440000";

async fn get_item(Path(id): Path<HyUuid>) -> Json<String> {
    Json(id.to_string())
}

async fn parse_id(Path(raw): Path<String>) -> Result<Json<HyUuid>, Error> {
    Ok(Json(HyUuid::parse(&raw)?))
}

async fn fails() -> Result<StatusCode, Error> {
    Err(Error::Db(DbErr::Custom(
        "connection refused: secret".to_owned(),
    )))
}

async fn list(Valid(Query(page)): Valid<Query<PaginationParam>>) -> Json<PageData<u64>> {
    Json(PageData::new((vec![page.page, page.size], 2)))
}

async fn list_raw(Query(page): Query<PaginationParam>) -> Json<Vec<u64>> {
    Json(vec![page.page, page.size])
}

async fn batch(Valid(Json(req)): Valid<Json<IDsReq>>) -> Json<Vec<String>> {
    Json(req.id.iter().map(ToString::to_string).collect())
}

#[derive(Debug, Deserialize, Validate)]
struct FilterReq {
    #[validate(custom(function = "unique_validator"))]
    tag: Vec<String>,
}

async fn filter(Valid(QsQuery(req)): Valid<QsQuery<FilterReq>>) -> Json<Vec<String>> {
    Json(req.tag)
}

async fn filter_raw(QsQuery(req): QsQuery<FilterReq>) -> Json<Vec<String>> {
    Json(req.tag)
}

async fn list_qs(Valid(QsQuery(page)): Valid<QsQuery<PaginationParam>>) -> Json<Vec<u64>> {
    Json(vec![page.page, page.size])
}

#[derive(Debug, Deserialize)]
struct ScalarReq {
    page: Option<u32>,
}

async fn scalar(QsQuery(req): QsQuery<ScalarReq>) -> Json<Option<u32>> {
    Json(req.page)
}

#[derive(Debug, Deserialize, Validate)]
struct CreateReq {
    #[validate(length(min = 1, max = 8))]
    name: String,
}

async fn create(Valid(Json(req)): Valid<Json<CreateReq>>) -> String {
    req.name.clone()
}

fn app() -> Router {
    Router::new()
        .route("/item/{id}", get(get_item))
        .route("/parse/{id}", get(parse_id))
        .route("/fail", get(fails))
        .route("/list", get(list))
        .route("/list-raw", get(list_raw))
        .route("/batch", post(batch))
        .route("/create", post(create))
        .route("/filter", get(filter))
        .route("/filter-raw", get(filter_raw))
        .route("/list-qs", get(list_qs))
        .route("/scalar", get(scalar))
}

fn get_req(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn post_json(uri: &str, body: String) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap()
}

fn call(req: Request<Body>) -> (StatusCode, String) {
    let res = block_on(app().oneshot(req)).unwrap();
    let status = res.status();
    let bytes = block_on(res.into_body().collect()).unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[test]
fn path_extracts_hyuuid() {
    let (status, body) = call(get_req(&format!("/item/{ID}")));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, format!("\"{ID}\""));

    let (status, _) = call(get_req("/item/not-a-uuid"));
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[test]
fn handler_result_error_is_into_response() {
    let (status, body) = call(get_req(&format!("/parse/{ID}")));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, format!("\"{ID}\""));

    let (status, body) = call(get_req("/parse/short"));
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body, "uuid error: uuid must be 36 bytes");

    // v1 UUID: right length, wrong version.
    let (status, body) = call(get_req("/parse/550e8400-e29b-11d4-a716-446655440000"));
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body, "uuid error: only uuid v4 is allowed");
}

#[test]
fn db_error_is_opaque_internal_error() {
    let (status, body) = call(get_req("/fail"));
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(body.is_empty());
}

#[test]
fn valid_query_applies_pagination_rules() {
    let (status, body) = call(get_req("/list"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, r#"{"total":2,"data":[1,10]}"#);

    let (status, body) = call(get_req("/list?page=2&size=20"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, r#"{"total":2,"data":[2,20]}"#);

    for uri in ["/list?page=0", "/list?size=0", "/list?size=101"] {
        let (status, _) = call(get_req(uri));
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri} should be rejected");
    }
}

#[test]
fn raw_query_is_not_validated() {
    // Validation is opt-in: plain axum extractors deserialize without running
    // `Validate` (same behavior as calling `validate()` manually).
    let (status, body) = call(get_req("/list-raw?page=0&size=101"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "[0,101]");
}

#[test]
fn valid_json_rejects_duplicate_ids() {
    let a = HyUuid::new();
    let b = HyUuid::new();
    let body = serde_json::json!({"id": [a.to_string(), b.to_string()]}).to_string();
    let (status, resp) = call(post_json("/batch", body));
    assert_eq!(status, StatusCode::OK);
    assert!(resp.contains(&a.to_string()));

    let dup = serde_json::json!({"id": [a.to_string(), a.to_string()]}).to_string();
    let (status, _) = call(post_json("/batch", dup));
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Malformed UUIDs are rejected by the JSON extractor before validation.
    let bad = serde_json::json!({"id": ["not-a-uuid"]}).to_string();
    let (status, _) = call(post_json("/batch", bad));
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[test]
fn valid_json_works_with_user_payloads() {
    let (status, body) = call(post_json("/create", r#"{"name":"abcd"}"#.to_owned()));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "abcd");

    let (status, _) = call(post_json("/create", r#"{"name":""}"#.to_owned()));
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(post_json("/create", r#"{"name":"123456789"}"#.to_owned()));
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[test]
fn qs_query_parses_repeated_brackets() {
    for uri in ["/filter?tag[]=a&tag[]=b", "/filter?tag%5B%5D=a&tag%5B%5D=b"] {
        let (status, body) = call(get_req(uri));
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert_eq!(body, r#"["a","b"]"#);
    }
}

#[test]
fn qs_query_validates_only_through_valid() {
    // `FilterReq::tag` must be unique; validation rejects duplicates.
    let (status, _) = call(get_req("/filter?tag[]=a&tag[]=a"));
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Without `Valid`, extraction only deserializes, like `Query`.
    let (status, body) = call(get_req("/filter-raw?tag[]=a&tag[]=a"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, r#"["a","a"]"#);
}

#[test]
fn qs_query_works_with_flat_and_validated_params() {
    let (status, body) = call(get_req("/list-qs?page=2&size=20"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "[2,20]");

    let (status, _) = call(get_req("/list-qs?page=0"));
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Missing required field: deserialization error from `Error::QsQuery`.
    let (status, _) = call(get_req("/filter"));
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[test]
fn qs_query_rejects_duplicate_scalar_and_bad_values() {
    let (status, body) = call(get_req("/scalar?page=1"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "1");

    let (status, body) = call(get_req("/scalar"));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, "null");

    for uri in ["/scalar?page=1&page=2", "/scalar?page=abc"] {
        let (status, body) = call(get_req(uri));
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert!(!body.is_empty());
    }
}
