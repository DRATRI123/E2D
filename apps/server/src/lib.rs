//! The server of BusinessOS as a library, so tests can start it in their own process.
mod api;
mod limit;
mod listen;
pub mod tls;

pub use api::{Options, router};
pub use listen::Listener;

use bos_storage_pg::Pg;

/// Answers requests until `stop` ends. Requests that run already are finished first.
pub async fn serve(
    pg: Pg,
    options: Options,
    listener: Listener,
    stop: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let app = router(pg, options).into_make_service_with_connect_info::<listen::Caller>();
    axum::serve(listener, app)
        .with_graceful_shutdown(stop)
        .await
}
