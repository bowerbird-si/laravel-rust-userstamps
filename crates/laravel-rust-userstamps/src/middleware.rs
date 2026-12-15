//! HTTP middleware that binds the request's authenticated user ID into a fresh userstamps scope.

use std::marker::PhantomData;

use laravel::auth::{Authenticatable, RequestGuard};
use laravel::http::{Middleware, Next, Request, Response};
use laravel_http::auth::{AuthCache, RequestUser};

use crate::model::StampId;
use crate::scope::Userstamps;

/// Middleware that captures the request's authenticated user ID (`Auth::id()` in PHP) for user
/// type `U` and runs the rest of the request inside a fresh userstamps scope.
///
/// Establishing a fresh scope at the HTTP boundary prevents outer task-local actor overrides,
/// custom resolvers, or suppression flags from leaking into nested requests.
///
/// Attach `UserstampsMiddleware::<User>::new()` to session-authenticated `web` route groups (or
/// stateless routes where a `RequestGuard` authenticates `User`). For routes authenticated by a
/// [`RequestGuard`] `G` — especially mixed-guard `web` routes that may also carry an ambient
/// session cookie for another user — attach [`UserstampsMiddleware::via::<G>()`] after
/// `Authenticate::via::<G>()` so stamping is strictly bound to `G` and never falls back to the
/// session cookie.
///
/// ```no_run
/// # use laravel::auth::Authenticatable;
/// # use laravel::hash::PasswordHash;
/// # #[derive(Clone)] pub struct User { pub id: i64 }
/// # impl Authenticatable for User {
/// #     type Id = i64;
/// #     fn auth_id(&self) -> i64 { self.id }
/// #     fn auth_password(&self) -> Option<&PasswordHash> { None }
/// #     fn remember_token(&self) -> Option<&str> { None }
/// # }
/// use laravel::Application;
/// use laravel_rust_userstamps::UserstampsMiddleware;
///
/// let _app = Application::configure()
///     .with_routing(|routes, _| {
///         routes.web(|route| {
///             route
///                 .middleware(UserstampsMiddleware::<User>::new())
///                 .group(|route| {
///                     route.post("/posts", || async { "created" });
///                 });
///         });
///     })
///     .create();
/// ```
///
/// If a route handler logs a user in or out mid-request with `auth.login(&user)` or
/// `auth.logout()`, wrap the subsequent model writes in [`Userstamps::with_auth`] so the live
/// [`laravel::auth::Auth`] state is read directly.
pub struct UserstampsMiddleware<U> {
    _user: PhantomData<fn() -> U>,
}

impl<U> Clone for UserstampsMiddleware<U> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<U> Copy for UserstampsMiddleware<U> {}

impl<U> Default for UserstampsMiddleware<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> std::fmt::Debug for UserstampsMiddleware<U> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserstampsMiddleware")
            .field("user", &std::any::type_name::<U>())
            .finish()
    }
}

impl<U> UserstampsMiddleware<U> {
    /// Creates middleware that binds the authenticated user ID for user type `U`.
    #[must_use]
    pub const fn new() -> Self {
        Self { _user: PhantomData }
    }
}

impl UserstampsMiddleware<()> {
    /// Creates middleware bound strictly to [`RequestGuard`] `G`.
    ///
    /// On stateless routes where `Authenticate::via::<G>()` already ran, reuses the cached
    /// principal attached by authentication without calling `G::user` a second time. On routes
    /// with a session, resolves `G` directly without reading the ambient session cookie, replacing
    /// any outer `UserstampsMiddleware` scope with a fresh scope containing only `G`'s principal.
    ///
    /// For protected routes using a stateful `RequestGuard` on a `web` (session) route, prefer
    /// [`Self::authenticate_via`] so authentication and stamping share a single `G::user` call.
    #[must_use]
    pub const fn via<G: RequestGuard>() -> UserstampsMiddlewareVia<G>
    where
        G::User: Authenticatable,
        <G::User as Authenticatable>::Id: StampId,
    {
        UserstampsMiddlewareVia::new()
    }

    /// Authenticates the request with [`RequestGuard`] `G` once (rejecting guests with `401
    /// Unauthorized`) and binds that exact authenticated principal into a fresh userstamps scope.
    ///
    /// Guarantees single evaluation for stateful guards and prevents ambient session cookies from
    /// ever supplying a principal on mixed-guard routes.
    #[must_use]
    pub const fn authenticate_via<G: RequestGuard>() -> AuthenticateAndStampVia<G>
    where
        G::User: Authenticatable,
        <G::User as Authenticatable>::Id: StampId,
    {
        AuthenticateAndStampVia::new()
    }
}

impl<U> Middleware for UserstampsMiddleware<U>
where
    U: Authenticatable,
    U::Id: StampId,
{
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let user_id = if request.session().is_ok() {
            // Session route: resolve authenticated user U (propagating provider/DB errors).
            if request.authenticated().await? {
                match request.user::<U>().await {
                    Ok(user) => user.map(|u| u.auth_id()),
                    // If `U` is not the session guard's type and no `RequestUser<U>` is set,
                    // `laravel::auth` returns a configuration message rather than a provider error;
                    // propagate genuine errors on session-guard types.
                    Err(err) if is_no_guard_error(&err) => None,
                    Err(err) => return Err(err),
                }
            } else {
                None
            }
        } else if request.authenticated().await? {
            // Stateless route (no session): `request.user::<U>()` succeeds only when a
            // `RequestGuard` (or `TestRequest::acting_as`) authenticated `U` itself. When a
            // different user type was authenticated, `request.user::<U>()` returns a no-guard
            // error without hitting any provider, so treat `U` as guest (`None`).
            match request.user::<U>().await {
                Ok(user) => user.map(|u| u.auth_id()),
                Err(err) if is_no_guard_error(&err) => None,
                Err(err) => return Err(err),
            }
        } else {
            None
        };

        Ok(Userstamps::run_in_fresh_http_scope(user_id, next.run(request)).await)
    }
}

/// Guard-specific middleware created by [`UserstampsMiddleware::via`] that stamps writes with the
/// principal returned by [`RequestGuard`] `G` alone, never falling back to a session cookie.
pub struct UserstampsMiddlewareVia<G> {
    _guard: PhantomData<fn() -> G>,
}

impl<G> Clone for UserstampsMiddlewareVia<G> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<G> Copy for UserstampsMiddlewareVia<G> {}

impl<G> Default for UserstampsMiddlewareVia<G> {
    fn default() -> Self {
        Self::new()
    }
}

impl<G> std::fmt::Debug for UserstampsMiddlewareVia<G> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserstampsMiddlewareVia")
            .field("guard", &std::any::type_name::<G>())
            .finish()
    }
}

impl<G> UserstampsMiddlewareVia<G> {
    /// Creates guard-bound userstamps middleware for [`RequestGuard`] `G`.
    #[must_use]
    pub const fn new() -> Self {
        Self { _guard: PhantomData }
    }
}

impl<G> Middleware for UserstampsMiddlewareVia<G>
where
    G: RequestGuard,
    G::User: Authenticatable,
    <G::User as Authenticatable>::Id: StampId,
{
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        // On stateless routes (no session), reuse the principal already attached by
        // `Authenticate::via::<G>()` or `TestRequest::acting_as::<G::User>()` before calling
        // `G::user`, avoiding double evaluation on stateful guards.
        if request.session().is_err() {
            let cached = match request.user::<G::User>().await {
                Ok(user) => user.map(|u| u.auth_id()),
                Err(err) if is_no_guard_error(&err) => None,
                Err(err) => return Err(err),
            };
            if cached.is_some() {
                return Ok(Userstamps::run_in_fresh_http_scope(cached, next.run(request)).await);
            }
        }

        let guard = laravel::container::resolve::<G>().await?;
        let user_id = guard.user(&mut request).await?.map(|user| user.auth_id());

        Ok(Userstamps::run_in_fresh_http_scope(user_id, next.run(request)).await)
    }
}

/// Combined authentication + userstamping middleware created by
/// [`UserstampsMiddleware::authenticate_via`] that evaluates [`RequestGuard`] `G` once, rejects
/// unauthenticated requests with `401 Unauthorized`, and binds that exact principal into a fresh
/// userstamps scope without reading any session cookie. Downstream auth lookups for `G::User`
/// start from the guard principal, including when earlier middleware cached session auth.
pub struct AuthenticateAndStampVia<G> {
    _guard: PhantomData<fn() -> G>,
}

impl<G> Clone for AuthenticateAndStampVia<G> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<G> Copy for AuthenticateAndStampVia<G> {}

impl<G> Default for AuthenticateAndStampVia<G> {
    fn default() -> Self {
        Self::new()
    }
}

impl<G> std::fmt::Debug for AuthenticateAndStampVia<G> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthenticateAndStampVia")
            .field("guard", &std::any::type_name::<G>())
            .finish()
    }
}

impl<G> AuthenticateAndStampVia<G> {
    /// Creates combined guard authentication and userstamping middleware for `G`.
    #[must_use]
    pub const fn new() -> Self {
        Self { _guard: PhantomData }
    }
}

impl<G> Middleware for AuthenticateAndStampVia<G>
where
    G: RequestGuard,
    G::User: Authenticatable,
    <G::User as Authenticatable>::Id: StampId,
{
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        let guard = laravel::container::resolve::<G>().await?;
        let Some(user) = guard.user(&mut request).await? else {
            return Err(laravel::abort(401));
        };
        let user_id = user.auth_id();
        let extensions = request.extensions_mut();
        RequestUser::insert(extensions, user);
        // Laravel 0.3 checks the auth cache before looking up the request user. A fresh
        // request-local cache also takes precedence over a previously populated context cache.
        extensions.insert(AuthCache::default());
        Ok(Userstamps::run_in_fresh_http_scope(Some(user_id), next.run(request)).await)
    }
}

fn is_no_guard_error(err: &laravel::Error) -> bool {
    let msg = err.to_string();
    msg.contains("no session guard logs in") || msg.contains("this route has no request guard and no session")
}
