//! HTTP middleware that binds the request's authenticated user ID into a fresh userstamps scope.

use std::marker::PhantomData;

use laravel::auth::{Authenticatable, RequestGuard};
use laravel::http::{Middleware, Next, Request, Response};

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
    /// Resolves `G` from the application container and authenticates the request through `G`
    /// alone, never reading an ambient session cookie. Replaces any outer `UserstampsMiddleware`
    /// scope (for example from an outer `web` route group) with a fresh scope containing only `G`'s
    /// resolved principal.
    #[must_use]
    pub const fn via<G: RequestGuard>() -> UserstampsMiddlewareVia<G>
    where
        G::User: Authenticatable,
        <G::User as Authenticatable>::Id: StampId,
    {
        UserstampsMiddlewareVia::new()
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
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let guard = laravel::container::resolve::<G>().await?;
        let user_id = match guard.user(&request).await? {
            Some(user) => Some(user.auth_id()),
            None if request.session().is_err() => {
                // On stateless routes, also honour `TestRequest::acting_as::<G::User>()` where no
                // credential header was supplied; because `request.session().is_err()`, this can
                // never fall back to a session cookie.
                match request.user::<G::User>().await {
                    Ok(user) => user.map(|u| u.auth_id()),
                    Err(err) if is_no_guard_error(&err) => None,
                    Err(err) => return Err(err),
                }
            }
            None => None,
        };

        Ok(Userstamps::run_in_fresh_http_scope(user_id, next.run(request)).await)
    }
}

fn is_no_guard_error(err: &laravel::Error) -> bool {
    let msg = err.to_string();
    msg.contains("no session guard logs in") || msg.contains("this route has no request guard and no session")
}
