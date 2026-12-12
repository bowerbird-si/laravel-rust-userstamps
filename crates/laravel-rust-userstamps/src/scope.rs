//! Task-local and context-scoped user ID resolution and userstamping toggles.

use std::any::{Any, TypeId, type_name};
use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::Arc;

use laravel::auth::{Auth, Authenticatable};
use laravel::context::{self, Context};
use laravel::model::Model;

use crate::model::StampId;

/// Type-erased async resolver returning a boxed user ID (`Id`) or `None`.
pub(crate) type BoxedResolverFuture =
    Pin<Box<dyn Future<Output = laravel::Result<Option<Box<dyn Any + Send + Sync>>>> + Send>>;

pub(crate) trait ErasedResolver: Send + Sync + 'static {
    fn resolve(&self) -> BoxedResolverFuture;
}

struct SyncResolver<Id, F> {
    func: F,
    _marker: std::marker::PhantomData<fn() -> Id>,
}

impl<Id, F> ErasedResolver for SyncResolver<Id, F>
where
    Id: StampId,
    F: Fn() -> Option<Id> + Send + Sync + 'static,
{
    fn resolve(&self) -> BoxedResolverFuture {
        let value = (self.func)().map(|id| Box::new(id) as Box<dyn Any + Send + Sync>);
        Box::pin(async move { Ok(value) })
    }
}

struct AsyncResolver<Id, F, Fut> {
    func: F,
    _marker: std::marker::PhantomData<fn() -> (Id, Fut)>,
}

impl<Id, F, Fut> ErasedResolver for AsyncResolver<Id, F, Fut>
where
    Id: StampId,
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = laravel::Result<Option<Id>>> + Send + 'static,
{
    fn resolve(&self) -> BoxedResolverFuture {
        let fut = (self.func)();
        Box::pin(async move {
            let value = fut.await?;
            Ok(value.map(|id| Box::new(id) as Box<dyn Any + Send + Sync>))
        })
    }
}

struct LiveAuthResolver<U: Authenticatable> {
    auth: Auth<U>,
}

impl<U> ErasedResolver for LiveAuthResolver<U>
where
    U: Authenticatable,
    U::Id: StampId,
{
    fn resolve(&self) -> BoxedResolverFuture {
        let auth = self.auth.clone();
        Box::pin(async move {
            let id = auth.id().await?;
            Ok(id.map(|id| Box::new(id) as Box<dyn Any + Send + Sync>))
        })
    }
}

pub(crate) fn sync_resolver<Id, F>(func: F) -> Arc<dyn ErasedResolver>
where
    Id: StampId,
    F: Fn() -> Option<Id> + Send + Sync + 'static,
{
    Arc::new(SyncResolver {
        func,
        _marker: std::marker::PhantomData,
    })
}

pub(crate) fn async_resolver<Id, F, Fut>(func: F) -> Arc<dyn ErasedResolver>
where
    Id: StampId,
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = laravel::Result<Option<Id>>> + Send + 'static,
{
    Arc::new(AsyncResolver {
        func,
        _marker: std::marker::PhantomData,
    })
}

/// Application-wide custom user ID resolvers registered via [`crate::UserstampsServiceProvider`].
#[derive(Clone, Default)]
pub(crate) struct AppResolverRegistry {
    resolvers: BTreeMap<TypeId, Arc<dyn ErasedResolver>>,
}

impl AppResolverRegistry {
    pub(crate) fn insert(&mut self, type_id: TypeId, resolver: Arc<dyn ErasedResolver>) {
        self.resolvers.insert(type_id, resolver);
    }

    pub(crate) fn get(&self, type_id: TypeId) -> Option<&Arc<dyn ErasedResolver>> {
        self.resolvers.get(&type_id)
    }
}

#[derive(Clone)]
enum AuthSlot {
    Static(Option<Arc<dyn Any + Send + Sync>>),
    Live(Arc<dyn ErasedResolver>),
}

#[derive(Clone, Default)]
struct ScopeState {
    auth_slots: BTreeMap<TypeId, AuthSlot>,
    guest_all: bool,
    custom_resolvers: BTreeMap<TypeId, Arc<dyn ErasedResolver>>,
    stamping_all: Option<bool>,
    stamping_models: BTreeMap<TypeId, bool>,
}

tokio::task_local! {
    static SCOPE: ScopeState;
}

fn current_scope() -> ScopeState {
    SCOPE.try_with(Clone::clone).unwrap_or_default()
}

fn downcast_boxed<Id: StampId>(boxed: Box<dyn Any + Send + Sync>) -> laravel::Result<Id> {
    boxed.downcast::<Id>().map(|id| *id).map_err(|_| {
        laravel::Error::from(std::io::Error::other(format!(
            "userstamps resolver returned a value that did not match `{}`",
            type_name::<Id>()
        )))
    })
}

fn model_context_key<M: Model>() -> String {
    format!("_userstamps.model.{}", type_name::<M>())
}

fn instance_context_key<M: Model>(key_repr: &str) -> String {
    format!("_userstamps.instance.{}:{key_repr}", type_name::<M>())
}

/// Entry point for resolving the current actor ID and controlling userstamping in async scopes.
///
/// Mirrors PHP's `Mattiverse\Userstamps\Userstamps` static facade (`resolveUsing`, `getUserId`)
/// alongside structured, concurrency-safe async scopes modeled after
/// `laravel::model::without_events`.
#[derive(Clone, Copy, Debug)]
pub struct Userstamps;

impl Userstamps {
    /// Runs `future` with `user_id` bound as the active authenticated user ID for type `Id`.
    ///
    /// Nested scopes override outer scopes and restore the previous user when `future` completes.
    /// A custom resolver registered via [`Self::resolve_using`] or
    /// [`crate::UserstampsServiceProvider::resolve_using`] takes precedence over the authenticated
    /// user, matching PHP's `Userstamps::resolveUsing()`.
    pub async fn acting_as<Id, F>(user_id: Id, future: F) -> F::Output
    where
        Id: StampId,
        F: IntoFuture,
    {
        let mut next = current_scope();
        next.auth_slots
            .insert(TypeId::of::<Id>(), AuthSlot::Static(Some(Arc::new(user_id))));
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with `user_id` (`Some(id)` for authenticated, `None` for guest) bound as the
    /// active authenticated user for type `Id`.
    pub async fn with_user<Id, F>(user_id: Option<Id>, future: F) -> F::Output
    where
        Id: StampId,
        F: IntoFuture,
    {
        let mut next = current_scope();
        next.auth_slots.insert(
            TypeId::of::<Id>(),
            AuthSlot::Static(user_id.map(|id| Arc::new(id) as Arc<dyn Any + Send + Sync>)),
        );
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` as an unauthenticated guest (no authenticated user ID for any `Id` type),
    /// overriding any outer [`Self::acting_as`] or [`Self::with_auth`] scope.
    pub async fn guest<F: IntoFuture>(future: F) -> F::Output {
        let mut next = current_scope();
        next.auth_slots.clear();
        next.guest_all = true;
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` backed by a live [`laravel::auth::Auth`] handle for user type `U`.
    ///
    /// Every userstamp write queries `auth.id().await`, so calls to `auth.login(&user)` and
    /// `auth.logout()` inside the handler take effect immediately.
    pub async fn with_auth<U, F>(auth: Auth<U>, future: F) -> F::Output
    where
        U: Authenticatable,
        U::Id: StampId,
        F: IntoFuture,
    {
        let mut next = current_scope();
        next.auth_slots.insert(
            TypeId::of::<U::Id>(),
            AuthSlot::Live(Arc::new(LiveAuthResolver { auth })),
        );
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with a custom synchronous user ID resolver overriding authentication
    /// (`Userstamps::resolveUsing(callable $callback)` in PHP).
    ///
    /// Returning `None` from `resolver` suppresses stamping even when a user is authenticated,
    /// matching PHP.
    pub async fn resolve_using<Id, F, Fut>(resolver: F, future: Fut) -> Fut::Output
    where
        Id: StampId,
        F: Fn() -> Option<Id> + Send + Sync + 'static,
        Fut: IntoFuture,
    {
        let mut next = current_scope();
        next.custom_resolvers
            .insert(TypeId::of::<Id>(), sync_resolver::<Id, F>(resolver));
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with a custom async fallible user ID resolver overriding authentication.
    pub async fn resolve_using_async<Id, F, RFut, Fut>(resolver: F, future: Fut) -> Fut::Output
    where
        Id: StampId,
        F: Fn() -> RFut + Send + Sync + 'static,
        RFut: Future<Output = laravel::Result<Option<Id>>> + Send + 'static,
        Fut: IntoFuture,
    {
        let mut next = current_scope();
        next.custom_resolvers
            .insert(TypeId::of::<Id>(), async_resolver::<Id, F, RFut>(resolver));
        SCOPE.scope(next, future.into_future()).await
    }

    /// Resolves the active user ID for type `Id` (`Userstamps::getUserId()` in PHP).
    ///
    /// Resolution precedence:
    /// 1. Active task-local custom resolver from [`Self::resolve_using`] or
    ///    [`Self::resolve_using_async`].
    /// 2. Application-level custom resolver registered via
    ///    [`crate::UserstampsServiceProvider::resolve_using`] (when inside a [`Context`]).
    /// 3. Active task-local authenticated user from [`crate::UserstampsMiddleware`],
    ///    [`Self::with_auth`], [`Self::acting_as`], [`Self::with_user`], or [`Self::guest`].
    /// 4. `None` (unauthenticated).
    ///
    /// # Errors
    ///
    /// Propagates errors returned by an async custom resolver or [`Auth::id`].
    pub async fn get_user_id<Id: StampId>() -> laravel::Result<Option<Id>> {
        let type_id = TypeId::of::<Id>();
        let scope = current_scope();

        if let Some(custom) = scope.custom_resolvers.get(&type_id) {
            return match custom.resolve().await? {
                Some(boxed) => Ok(Some(downcast_boxed::<Id>(boxed)?)),
                None => Ok(None),
            };
        }

        if Context::current().is_some()
            && let Ok(registry) = laravel::container::resolve::<AppResolverRegistry>().await
            && let Some(custom) = registry.get(type_id)
        {
            return match custom.resolve().await? {
                Some(boxed) => Ok(Some(downcast_boxed::<Id>(boxed)?)),
                None => Ok(None),
            };
        }

        match scope.auth_slots.get(&type_id) {
            Some(AuthSlot::Static(Some(val))) => Ok(val.downcast_ref::<Id>().cloned()),
            Some(AuthSlot::Static(None)) => Ok(None),
            Some(AuthSlot::Live(resolver)) => match resolver.resolve().await? {
                Some(boxed) => Ok(Some(downcast_boxed::<Id>(boxed)?)),
                None => Ok(None),
            },
            None => {
                let _ = scope.guest_all;
                Ok(None)
            }
        }
    }

    /// Runs `future` with automatic userstamping disabled for all models.
    pub async fn without_userstamping<F: IntoFuture>(future: F) -> F::Output {
        let mut next = current_scope();
        next.stamping_all = Some(false);
        next.stamping_models.clear();
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with automatic userstamping enabled for all models, overriding any outer
    /// [`Self::without_userstamping`] scope.
    pub async fn with_userstamping<F: IntoFuture>(future: F) -> F::Output {
        let mut next = current_scope();
        next.stamping_all = Some(true);
        next.stamping_models.clear();
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with automatic userstamping disabled for model `M`.
    pub async fn without_userstamping_for<M: Model, F: IntoFuture>(future: F) -> F::Output {
        let mut next = current_scope();
        next.stamping_models.insert(TypeId::of::<M>(), false);
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with automatic userstamping enabled for model `M`, overriding any outer
    /// suppression for `M`.
    pub async fn with_userstamping_for<M: Model, F: IntoFuture>(future: F) -> F::Output {
        let mut next = current_scope();
        next.stamping_models.insert(TypeId::of::<M>(), true);
        SCOPE.scope(next, future.into_future()).await
    }

    /// Disables userstamping for model type `M` in the current [`Context`].
    ///
    /// Takes effect until [`Self::start_userstamping_for`] is called or the current context ends.
    /// Does nothing when called outside a Laravel [`Context`].
    pub fn stop_userstamping_for<M: Model>() {
        if Context::current().is_some() {
            context::add_hidden(&model_context_key::<M>(), false);
        }
    }

    /// Re-enables userstamping for model type `M` in the current [`Context`].
    pub fn start_userstamping_for<M: Model>() {
        if Context::current().is_some() {
            context::forget_hidden(&model_context_key::<M>());
        }
    }

    /// Returns whether userstamping is currently enabled for model type `M`.
    #[must_use]
    pub fn is_userstamping_for<M: Model>() -> bool {
        let scope = current_scope();
        if let Some(&flag) = scope.stamping_models.get(&TypeId::of::<M>()) {
            return flag;
        }
        if let Some(flag) = scope.stamping_all {
            return flag;
        }
        !(Context::current().is_some()
            && context::get_hidden::<bool>(&model_context_key::<M>()) == Some(false))
    }

    pub(crate) fn stop_instance<M: Model>(key_repr: &str) {
        if Context::current().is_some() {
            context::add_hidden(&instance_context_key::<M>(key_repr), false);
        }
    }

    pub(crate) fn start_instance<M: Model>(key_repr: &str) {
        if Context::current().is_some() {
            context::forget_hidden(&instance_context_key::<M>(key_repr));
        }
    }

    pub(crate) fn is_instance_userstamping<M: Model>(key_repr: &str) -> bool {
        let scope = current_scope();
        if let Some(&flag) = scope.stamping_models.get(&TypeId::of::<M>()) {
            return flag;
        }
        if let Some(flag) = scope.stamping_all {
            return flag;
        }
        if Context::current().is_some() {
            if context::get_hidden::<bool>(&model_context_key::<M>()) == Some(false) {
                return false;
            }
            if context::get_hidden::<bool>(&instance_context_key::<M>(key_repr)) == Some(false) {
                return false;
            }
        }
        true
    }
}
