//! HTTP middleware that binds the request's authenticated user ID into the userstamps scope.

use std::marker::PhantomData;

use laravel::auth::Authenticatable;
use laravel::http::{Middleware, Next, Request, Response};

use crate::model::StampId;
use crate::scope::Userstamps;

/// Middleware that captures the request's authenticated user ID (`Auth::id()` in PHP) and makes
/// it available to model hooks (`Hooks::creating`, `Hooks::updating`) and query helpers for the
/// duration of the request.
///
/// Attach this middleware to your `web` or API route group (after session or request-guard
/// authentication middleware):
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
/// On routes with no session and no request guard, `request.authenticated()` returns `false` and
/// the request runs as a guest (`None`) without failing.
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
    /// Creates the middleware for authenticated user type `U`.
    #[must_use]
    pub const fn new() -> Self {
        Self { _user: PhantomData }
    }
}

impl<U> Middleware for UserstampsMiddleware<U>
where
    U: Authenticatable,
    U::Id: StampId,
{
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let user_id = if request.authenticated().await? {
            request.user::<U>().await?.map(|user| user.auth_id())
        } else {
            None
        };
        Ok(Userstamps::with_user(user_id, next.run(request)).await)
    }
}
