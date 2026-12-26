# 0.1.0

- Port `actix-cloud-extra` to Axum Cloud and rename the crates to
  `axum-cloud-extra` / `axum-cloud-extra-macros`.
- Add the `axum` feature: `Error` implements `axum::response::IntoResponse`
  (UUID and pagination errors return `400` with a plain-text message, `Db`
  returns an opaque `500`), and `axum` / `axum-valid` are re-exported so
  `Valid<Query<T>>` / `Valid<Json<T>>` extraction works out of the box.
- Split the `api` module into `pagination`, `condition` and `request`
  submodules (public paths unchanged).
- `seaorm` now enables `axum-cloud-extra-macros?/seaorm`, so it no longer
  pulls in the proc-macro crate on its own.
- Drop the `logger` feature: axum-cloud ships its own logger.
