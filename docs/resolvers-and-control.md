# Resolvers and control

Control how user IDs are resolved across HTTP requests, background jobs, and custom resolvers, and pause or resume userstamping per scope, model type, or instance.

## Resolution precedence

Every userstamp write resolves the active actor through `Userstamps::get_user_id::<Id>().await?` in this order:

1. **Task-local custom resolver** — `Userstamps::resolve_using` or `Userstamps::resolve_using_async`.
2. **Application-level custom resolver** — `UserstampsServiceProvider::resolve_using` or `resolve_using_async` (stored in the Laravel service container, isolated per `Application` instance).
3. **Active authenticated user** — `UserstampsMiddleware<U>`, `Userstamps::with_auth`, `Userstamps::acting_as`, `Userstamps::with_user`, or `Userstamps::guest`.
4. **`None`** — unauthenticated; leaves `created_by` and `deleted_by` as `NULL` and leaves existing `updated_by` untouched.

When a custom resolver returns `None`, it overrides any authenticated user and suppresses stamping for that write, matching PHP's `Userstamps::resolveUsing(fn () => null)`.

## HTTP middleware and live authentication

Attach `UserstampsMiddleware::<User>::new()` to session-authenticated `web` route groups. It establishes a fresh scope at the HTTP boundary so outer task-local overrides or custom resolvers never leak into nested requests:

```rust
use laravel::Application;
use laravel_rust_userstamps::UserstampsMiddleware;

fn app_with_middleware() -> laravel::foundation::ApplicationBuilder {
    Application::configure().with_routing(|routes, _| {
        routes.web(|web| {
            web.middleware(UserstampsMiddleware::<User>::new())
                .group(|web| {
                    web.post("/posts", store_post);
                });
        });
    })
}
```

For routes authenticated by a `RequestGuard` `G` (including mixed-guard `web` routes where a browser may also send a session cookie), attach `UserstampsMiddleware::authenticate_via::<G>()` (which authenticates via `G` once, rejects guests with `401`, and stamps `G`'s principal in a fresh scope without ever reading a session cookie), or attach `UserstampsMiddleware::via::<G>()` after `Authenticate::via::<G>()` on stateless routes (which reuses the cached principal without re-running `G`):

```rust
use laravel::Application;
use laravel::auth::Authenticate;
use laravel_rust_userstamps::UserstampsMiddleware;

fn api_route_with_guard() -> laravel::foundation::ApplicationBuilder {
    Application::configure().with_routing(|routes, _| {
        routes.api(|api| {
            api.middleware(Authenticate::via::<ApiClientGuard>())
                .middleware(UserstampsMiddleware::via::<ApiClientGuard>())
                .group(|api| {
                    api.post("/items", store_item);
                });
        });
    })
}
```

On stateless routes with no session and no matching request guard, `UserstampsMiddleware::<U>::new()` runs the handler as a guest (`None`) without failing.

When a single handler calls `auth.login(&user)` or `auth.logout()` and then writes models in the same request, wrap those writes in `Userstamps::with_auth(auth.clone(), ...)` so each write reads `auth.id().await` live:

```rust
use laravel::auth::Auth;
use laravel::model::create;
use laravel_rust_userstamps::Userstamps;

async fn login_and_create(auth: Auth<User>, user: User) -> laravel::Result<Post> {
    auth.login(&user).await?;
    Userstamps::with_auth(auth, create!(Post { title: "First post" })).await
}
```

## Custom resolvers

Register an application-wide custom resolver in `UserstampsServiceProvider` (matching `Userstamps::resolveUsing` in PHP's `AppServiceProvider::boot`):

```rust
use laravel::Application;
use laravel_rust_userstamps::UserstampsServiceProvider;

fn app_with_custom_resolver() -> laravel::foundation::ApplicationBuilder {
    Application::configure().with_providers(|providers| {
        providers.add(UserstampsServiceProvider::new().resolve_using(|| Some(100_i64)));
    })
}
```

Because the resolver lives in the application container rather than a process-global static, parallel `Application` instances in tests never interfere with each other.

For one-off overrides in jobs or tests, use `Userstamps::resolve_using` (synchronous) or `Userstamps::resolve_using_async` (async and fallible):

```rust
use laravel::model::create;
use laravel_rust_userstamps::Userstamps;

async fn system_write() -> laravel::Result<Post> {
    Userstamps::resolve_using(|| Some(999_i64), create!(Post { title: "System" })).await
}
```

## Pausing and resuming userstamping

All scoping helpers take `IntoFuture` and capture outer scopes lazily when polled, so nested scopes compose predictably.

### Async scopes (recommended)

Use task-local scopes to pause userstamping across any async block, including `create!` calls before a row has a primary key:

- `Userstamps::without_userstamping(future)` — disables userstamping for all models.
- `Userstamps::with_userstamping(future)` — re-enables userstamping inside an outer suppression scope.
- `Userstamps::without_userstamping_for::<Post>(future)` — disables userstamping for `Post` only.
- `Userstamps::with_userstamping_for::<Post>(future)` — re-enables userstamping for `Post` inside an outer suppression scope.

### Imperative per-instance and per-model controls

For parity with PHP's `$model->stopUserstamping()`, `$model->startUserstamping()`, and `$model->isUserstamping()`:

- `post.stop_userstamping()` — pauses userstamping for `post`'s `(model type, key)` inside the current `laravel::Context`. Other instances of `Post` with different keys stay active.
- `post.start_userstamping()` — resumes userstamping for `post`.
- `post.is_userstamping()` — returns whether userstamping is active for `post`.
- `Userstamps::stop_userstamping_for::<Post>()` / `start_userstamping_for::<Post>()` / `is_userstamping_for::<Post>()` — pauses or resumes all writes for model type `Post` inside the current `laravel::Context`.

Per-instance and per-model imperative flags are stored in non-serialized in-memory `laravel::context::once` memos (keyed by model type, connection name, and primary key), so they never leak into queued jobs and clear automatically when the request, command, job, or `app.scope` ends.

Scoped actor and resolver bindings use `tokio::task_local!` bound to the originating `laravel::Context`. Entering a different `Application::scope`, nested request, or queued job starts clean, and plain `tokio::spawn` tasks must re-bind an actor explicitly (`Userstamps::acting_as(...)` or `Userstamps::with_user(...)`).
