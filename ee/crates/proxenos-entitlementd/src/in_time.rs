// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial
// Copyright 2026 Proxenos Systems PBC

//! The time a request's content may take: [`InTime`].

use std::time::Duration;

use axum::extract::{FromRequest, Request};
use axum::http::StatusCode;
use axum::http::header::CONNECTION;
use axum::response::{IntoResponse, Response};

use crate::routes::refusal;

/// How long the content of a request may take, from the end of its headers to
/// its last byte. A seat gives up its own voucher fetch after the same time, and
/// the largest content accepted here, 64 KiB, needs about 2 KiB per second.
pub const CONTENT_DEADLINE: Duration = Duration::from_secs(30);

/// The extractor `T`, with [`CONTENT_DEADLINE`] for all of its work. Every
/// handler that reads content takes it through this.
///
/// The handler begins after it, so no work of its own counts: a first purchase
/// may wait for Apple as long as before. `T`'s own refusals pass through as they
/// are. Past the deadline the answer is `408 request_timeout`, and since the
/// content was not read to its end, the connection is closed. It logs nothing,
/// like the refusals of `T`.
pub struct InTime<T>(pub T);

impl<S, T> FromRequest<S> for InTime<T>
where
    S: Send + Sync,
    T: FromRequest<S>,
{
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Response> {
        match tokio::time::timeout(CONTENT_DEADLINE, T::from_request(request, state)).await {
            Ok(Ok(content)) => Ok(Self(content)),
            Ok(Err(rejection)) => Err(rejection.into_response()),
            Err(_) => Err((
                [(CONNECTION, "close")],
                refusal(StatusCode::REQUEST_TIMEOUT, "request_timeout"),
            )
                .into_response()),
        }
    }
}
