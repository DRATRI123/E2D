//! The addresses of the server. Every request names its own rights again; nothing is trusted from
//! the device. Errors carry a stable code, never a text of the database.
use crate::limit::Limiter;
use crate::listen::Caller;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bos_storage_pg::{Error, Invite, NewBusiness, Pg, Who};
use bos_sync::wire::{Hello, MAX_BODY, Part, Pulled, Push, Pushed, Session};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tower_http::compression::CompressionLayer;
use tower_http::decompression::RequestDecompressionLayer;
use tower_http::timeout::TimeoutLayer;

const SMALL: usize = 16 << 10;
const PICTURE: usize = 4 << 20;

#[derive(Debug, Clone)]
pub struct Options {
    /// A web server in front of this one tells the real address of the caller.
    pub behind_proxy: bool,
    /// Largest backup file of one device.
    pub max_backup: usize,
    /// The server's own certificate, for devices to compare with the fingerprint.
    pub certificate: Option<Vec<u8>>,
    /// Sign-in tries of one address in a minute.
    pub tries_per_minute: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            behind_proxy: false,
            max_backup: 256 << 20,
            certificate: None,
            tries_per_minute: 10,
        }
    }
}

struct App {
    pg: Pg,
    options: Options,
    usual: Limiter,
    sign_in: Limiter,
    /// Passwords are slow on purpose, so only a few at a time.
    hashing: Semaphore,
    /// Backups are big, so only a few in memory at a time.
    big: Semaphore,
}

type Shared = State<Arc<App>>;
type Answer<T> = Result<Json<T>, Fault>;

pub struct Fault(Error);

impl From<Error> for Fault {
    fn from(e: Error) -> Self {
        Self(e)
    }
}

impl IntoResponse for Fault {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            Error::NotSignedIn | Error::WrongPassword => StatusCode::UNAUTHORIZED,
            Error::Removed | Error::NotAllowed => StatusCode::FORBIDDEN,
            Error::TooManyTries => StatusCode::TOO_MANY_REQUESTS,
            Error::NotFound => StatusCode::NOT_FOUND,
            Error::LoginTaken | Error::NotReady | Error::NewerApp => StatusCode::CONFLICT,
            Error::BadCode | Error::Invalid(_) | Error::Refused { .. } => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            e => {
                // The kind of fault only: a message of the database can hold names and numbers.
                eprintln!("fault: {}", e.kind());
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        (status, Json(json!({ "error": self.0.code() }))).into_response()
    }
}

/// The signed-in person of a request.
struct Me(Who, String);

impl FromRequestParts<Arc<App>> for Me {
    type Rejection = Fault;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, Fault> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(Error::NotSignedIn)?;
        Ok(Self(app.pg.who(token).await?, token.to_string()))
    }
}

pub fn router(pg: Pg, options: Options) -> Router {
    let app = Arc::new(App {
        pg,
        usual: Limiter::new(300, 600),
        sign_in: Limiter::new(options.tries_per_minute, options.tries_per_minute),
        hashing: Semaphore::new(2),
        big: Semaphore::new(2),
        options,
    });
    let doors = Router::new()
        .route("/v1/register", post(register))
        .route("/v1/join", post(join))
        .route("/v1/sign-in", post(sign_in))
        .route("/v1/password", post(password))
        .route_layer(middleware::from_fn_with_state(app.clone(), few_tries))
        .layer(DefaultBodyLimit::max(SMALL));
    let small = Router::new()
        .route("/v1/refresh", post(refresh))
        .route("/v1/sign-out", post(sign_out))
        .route("/v1/hello", get(hello))
        .route("/v1/first/done", post(first_done))
        .route("/v1/invites", post(invite))
        .route("/v1/held", get(held))
        .route("/v1/held/{id}", post(decide))
        .route("/v1/pictures", get(missing_pictures))
        .route("/v1/space", get(space))
        .route("/v1/backups/{id}", get(backup))
        .layer(DefaultBodyLimit::max(SMALL));
    let changes = Router::new()
        .route("/v1/changes", get(pull).post(push))
        .route("/v1/first/part", post(first_part))
        .layer(DefaultBodyLimit::max(MAX_BODY));
    let pictures = Router::new()
        .route("/v1/pictures/{sha256}", get(picture).put(put_picture))
        .layer(DefaultBodyLimit::max(PICTURE));
    let backups = Router::new()
        .route("/v1/backups", get(backups).post(put_backup))
        .layer(DefaultBodyLimit::max(app.options.max_backup));
    let quick =
        doors
            .merge(small)
            .merge(changes)
            .merge(pictures)
            .layer(TimeoutLayer::with_status_code(
                StatusCode::REQUEST_TIMEOUT,
                Duration::from_secs(120),
            ));
    // A backup over a slow line takes long.
    let slow = backups.layer(TimeoutLayer::with_status_code(
        StatusCode::REQUEST_TIMEOUT,
        Duration::from_secs(3600),
    ));
    quick
        .merge(slow)
        .layer(RequestDecompressionLayer::new())
        .layer(CompressionLayer::new())
        .route("/health", get(health))
        .route("/certificate", get(certificate))
        .fallback(|| async { Fault(Error::NotFound) })
        .layer(middleware::from_fn_with_state(app.clone(), usual_rate))
        .with_state(app)
}

// -------------------------------------------------------------------- limits

fn caller(app: &App, from: Caller, headers: &HeaderMap) -> IpAddr {
    let told = || {
        // The last address was added by our own web server; the ones before it can be invented.
        let last = headers.get_all("x-forwarded-for").iter().next_back()?;
        last.to_str().ok()?.rsplit(',').next()?.trim().parse().ok()
    };
    app.options
        .behind_proxy
        .then(told)
        .flatten()
        .unwrap_or(from.0.ip())
}

async fn usual_rate(
    State(app): Shared,
    ConnectInfo(from): ConnectInfo<Caller>,
    request: Request,
    next: Next,
) -> Response {
    if !app.usual.allows(caller(&app, from, request.headers())) {
        return Fault(Error::TooManyTries).into_response();
    }
    let mut answer = next.run(request).await;
    let h = answer.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    answer
}

async fn few_tries(
    State(app): Shared,
    ConnectInfo(from): ConnectInfo<Caller>,
    request: Request,
    next: Next,
) -> Response {
    if !app.sign_in.allows(caller(&app, from, request.headers())) {
        return Fault(Error::TooManyTries).into_response();
    }
    let _turn = app.hashing.acquire().await;
    next.run(request).await
}

async fn health(State(app): Shared) -> Result<&'static str, Fault> {
    app.pg.ping().await?;
    Ok("ok")
}

async fn certificate(State(app): Shared) -> Result<Vec<u8>, Fault> {
    Ok(app.options.certificate.clone().ok_or(Error::NotFound)?)
}

// -------------------------------------------------------------------- sign-in

#[derive(Deserialize)]
struct RegisterBody {
    code: String,
    org: String,
    user: String,
    device: String,
    login: String,
    password: String,
}

async fn register(State(app): Shared, Json(b): Json<RegisterBody>) -> Answer<Session> {
    let new = NewBusiness {
        code: b.code,
        org: b.org,
        user: b.user,
        device: b.device,
        login: b.login,
        password: b.password,
    };
    Ok(Json(app.pg.register(&new).await?))
}

#[derive(Deserialize)]
struct JoinBody {
    code: String,
    login: String,
    password: String,
    #[serde(default)]
    device_name: String,
}

async fn join(State(app): Shared, Json(b): Json<JoinBody>) -> Answer<Session> {
    Ok(Json(
        app.pg
            .join(&b.code, &b.login, &b.password, &b.device_name)
            .await?,
    ))
}

#[derive(Deserialize)]
struct SignInBody {
    login: String,
    password: String,
    #[serde(default)]
    device_name: String,
    /// Known already: the same phone signs in again.
    #[serde(default)]
    device: String,
}

async fn sign_in(State(app): Shared, Json(b): Json<SignInBody>) -> Answer<Session> {
    if !b.device.is_empty() {
        let again = app.pg.sign_in_again(&b.login, &b.password, &b.device);
        return Ok(Json(again.await?));
    }
    Ok(Json(
        app.pg
            .sign_in(&b.login, &b.password, &b.device_name)
            .await?,
    ))
}

#[derive(Deserialize)]
struct PasswordBody {
    old: String,
    new: String,
}

async fn password(
    State(app): Shared,
    Me(who, _): Me,
    Json(b): Json<PasswordBody>,
) -> Answer<Value> {
    app.pg.change_password(&who, &b.old, &b.new).await?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct RefreshBody {
    refresh_token: String,
}

async fn refresh(State(app): Shared, Json(b): Json<RefreshBody>) -> Answer<Session> {
    Ok(Json(app.pg.refresh(&b.refresh_token).await?))
}

async fn sign_out(State(app): Shared, Me(_, token): Me) -> Answer<Value> {
    app.pg.sign_out(&token).await?;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct InviteBody {
    user: String,
}

async fn invite(State(app): Shared, Me(who, _): Me, Json(b): Json<InviteBody>) -> Answer<Invite> {
    Ok(Json(app.pg.invite(&who, &b.user).await?))
}

// -------------------------------------------------------------------- sync

async fn hello(State(app): Shared, Me(who, _): Me) -> Answer<Hello> {
    Ok(Json(app.pg.hello(&who).await?))
}

#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: i64,
    #[serde(default)]
    loading: bool,
}

async fn pull(State(app): Shared, Me(who, _): Me, Query(q): Query<After>) -> Answer<Pulled> {
    Ok(Json(app.pg.pull(&who, q.after, q.loading).await?))
}

async fn push(State(app): Shared, Me(who, _): Me, Json(b): Json<Push>) -> Answer<Pushed> {
    Ok(Json(Pushed {
        acks: app.pg.push(&who, &b.events).await?,
    }))
}

async fn first_part(State(app): Shared, Me(who, _): Me, Json(p): Json<Part>) -> Answer<Value> {
    app.pg.first_part(&who, &p).await?;
    Ok(Json(json!({})))
}

async fn first_done(State(app): Shared, Me(who, _): Me) -> Answer<Hello> {
    app.pg.first_done(&who).await?;
    Ok(Json(app.pg.hello(&who).await?))
}

async fn held(State(app): Shared, Me(who, _): Me) -> Answer<Value> {
    Ok(Json(json!(app.pg.held(&who).await?)))
}

#[derive(Deserialize)]
struct DecideBody {
    accept: bool,
}

async fn decide(
    State(app): Shared,
    Me(who, _): Me,
    Path(id): Path<String>,
    Json(b): Json<DecideBody>,
) -> Answer<Value> {
    app.pg.decide(&who, &id, b.accept).await?;
    Ok(Json(json!({})))
}

// -------------------------------------------------------------------- files

fn plain(content: Vec<u8>) -> Response {
    (
        [(header::CONTENT_TYPE, "application/octet-stream")],
        content,
    )
        .into_response()
}

async fn missing_pictures(State(app): Shared, Me(who, _): Me) -> Answer<Vec<String>> {
    Ok(Json(app.pg.missing_pictures(&who).await?))
}

async fn put_picture(
    State(app): Shared,
    Me(who, _): Me,
    Path(sha256): Path<String>,
    content: Bytes,
) -> Answer<Value> {
    app.pg.put_picture(&who, &sha256, &content).await?;
    Ok(Json(json!({})))
}

async fn picture(
    State(app): Shared,
    Me(who, _): Me,
    Path(sha256): Path<String>,
) -> Result<Response, Fault> {
    Ok(plain(app.pg.picture(&who, &sha256).await?))
}

async fn put_backup(
    State(app): Shared,
    Me(who, _): Me,
    request: Request,
) -> Result<Response, Fault> {
    let _place = app.big.acquire().await;
    let content = axum::body::to_bytes(request.into_body(), app.options.max_backup)
        .await
        .map_err(|_| Error::Invalid("backup"))?;
    Ok(Json(json!(app.pg.put_backup(&who, &content).await?)).into_response())
}

async fn backups(State(app): Shared, Me(who, _): Me) -> Answer<Value> {
    Ok(Json(json!(app.pg.backups(&who).await?)))
}

async fn backup(
    State(app): Shared,
    Me(who, _): Me,
    Path(id): Path<String>,
) -> Result<Response, Fault> {
    let _place = app.big.acquire().await;
    Ok(plain(app.pg.backup(&who, &id).await?))
}

async fn space(State(app): Shared, Me(who, _): Me) -> Answer<Value> {
    let (pictures, backups) = app.pg.space(&who).await?;
    Ok(Json(json!({ "pictures": pictures, "backups": backups })))
}
