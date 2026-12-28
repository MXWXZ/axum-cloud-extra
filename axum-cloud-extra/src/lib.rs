#![cfg_attr(docsrs, feature(doc_cfg))]
//! Extra tools for [Axum Cloud](https://github.com/MXWXZ/axum-cloud).
//!
//! Everything is organized in small modules, each behind a cargo feature so
//! you only compile what you need:
//!
//! - `hyuuid`: [`HyUuid`], a strictly hyphenated UUID wrapper used as the universal ID type.
//! - `axum`: axum integration — [`Error`] implements `axum::response::IntoResponse`,
//!   and the `axum` and `axum-valid` crates are re-exported for convenience.
//! - `api`: REST API helpers such as [`api::PageData`], [`api::PaginationParam`], [`api::QsQuery`] and [`api::Condition`].
//! - `entity`: SeaORM entity helpers like [`entity::VecString`] and [`entity::DefaultColumnTrait`].
//! - `seaorm`: SeaORM query helpers like [`api::SelectPage`], [`api::IntoExpr`] and [`api::Condition`].
//! - `macros`: re-export of the proc macros (`default_repo`, `entity_id`, ...).
//! - `utils`: [`utils::StringUtil`] and [`utils::DataUrl`] (also pulled in by `api`).
//!
//! The `hyuuid` feature also provides the crate-wide [`Error`] and [`Result`]
//! types returned by all fallible APIs (including the `default_repo` macros).
//!
//! Default features: `axum`, `api`, `entity`, `seaorm` and `macros`, which
//! enable `hyuuid` and `utils` transitively.

#[cfg(feature = "axum")]
pub use axum;
#[cfg(feature = "axum")]
pub use axum_valid;
#[cfg(feature = "macros")]
pub mod macros {
    pub use axum_cloud_extra_macros::*;
}
#[cfg(feature = "api")]
pub mod api;
#[cfg(feature = "entity")]
pub mod entity;
#[cfg(feature = "hyuuid")]
pub mod error;
#[cfg(feature = "hyuuid")]
pub mod hyuuid;
#[cfg(feature = "utils")]
pub mod utils;

#[cfg(feature = "hyuuid")]
pub use error::{Error, Result};
#[cfg(feature = "hyuuid")]
pub use hyuuid::HyUuid;
