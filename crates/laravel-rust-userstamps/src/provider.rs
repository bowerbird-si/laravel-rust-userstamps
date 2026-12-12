//! Service provider registering application-scoped userstamps resolvers.

use std::any::TypeId;

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::model::StampId;
use crate::scope::{AppResolverRegistry, async_resolver, sync_resolver};

/// Registers application-level userstamps configuration with a Laravel for Rust application.
///
/// Mirrors PHP's `Mattiverse\Userstamps\UserstampsServiceProvider` and
/// `Userstamps::resolveUsing()` registered in `AppServiceProvider::boot()`, storing custom
/// resolvers in the application container instead of global mutable state so parallel tests and
/// multi-application runtimes remain isolated.
///
/// ```no_run
/// use laravel::Application;
/// use laravel_rust_userstamps::UserstampsServiceProvider;
///
/// let _app = Application::configure()
///     .with_providers(|providers| {
///         providers.add(UserstampsServiceProvider::new().resolve_using(|| Some(42_i64)));
///     })
///     .create();
/// ```
#[derive(Clone, Default)]
pub struct UserstampsServiceProvider {
    registry: AppResolverRegistry,
}

impl std::fmt::Debug for UserstampsServiceProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserstampsServiceProvider")
            .finish_non_exhaustive()
    }
}

impl UserstampsServiceProvider {
    /// Creates a service provider with default authentication resolution.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a synchronous custom user ID resolver for user ID type `Id`
    /// (`Userstamps::resolveUsing(callable $callback)` in PHP).
    ///
    /// Overrides the authenticated user ID for every model using `Id`.
    #[must_use]
    pub fn resolve_using<Id, F>(mut self, resolver: F) -> Self
    where
        Id: StampId,
        F: Fn() -> Option<Id> + Send + Sync + 'static,
    {
        self.registry
            .insert(TypeId::of::<Id>(), sync_resolver::<Id, F>(resolver));
        self
    }

    /// Registers an async fallible custom user ID resolver for user ID type `Id`.
    #[must_use]
    pub fn resolve_using_async<Id, F, Fut>(mut self, resolver: F) -> Self
    where
        Id: StampId,
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = laravel::Result<Option<Id>>> + Send + 'static,
    {
        self.registry
            .insert(TypeId::of::<Id>(), async_resolver::<Id, F, Fut>(resolver));
        self
    }
}

impl ServiceProvider for UserstampsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.instance(self.registry.clone());
    }
}
