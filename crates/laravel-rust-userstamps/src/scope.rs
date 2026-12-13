//! Task-local and context-scoped user ID resolution and userstamping toggles.

use std::any::{Any, TypeId, type_name};
use std::collections::{BTreeMap, HashSet};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Poll, Wake, Waker};
use std::thread::{self, Thread};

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

/// In-memory per-`Context` state stored in `laravel::context::once` memos.
///
/// Unlike `laravel::context::add_hidden`, memoized values are NEVER serialized into queued job
/// payloads (`laravel::queue`), so imperative suppression (`stop_userstamping` /
/// `stop_userstamping_for`) cannot leak into background workers and drops automatically when the
/// request or `Application::scope` ends.
struct ContextSlot {
    id: u64,
    stopped_models: Mutex<HashSet<TypeId>>,
    stopped_instances: Mutex<HashSet<(TypeId, String, String)>>,
}

static NEXT_CONTEXT_ID: AtomicU64 = AtomicU64::new(1);

impl ContextSlot {
    fn new() -> Self {
        Self {
            id: NEXT_CONTEXT_ID.fetch_add(1, Ordering::Relaxed),
            stopped_models: Mutex::new(HashSet::new()),
            stopped_instances: Mutex::new(HashSet::new()),
        }
    }
}

fn lock_set<T>(mutex: &Mutex<HashSet<T>>) -> std::sync::MutexGuard<'_, HashSet<T>> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn init_context_slot() -> Arc<ContextSlot> {
    #[cfg(test)]
    tests::maybe_pause_init().await;
    Arc::new(ContextSlot::new())
}

async fn context_slot_async() -> Option<Arc<ContextSlot>> {
    Context::current()?;
    Some(context::once(init_context_slot).await)
}

struct ThreadWake(Thread);

impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

/// The initializer never suspends. A pending poll means another thread is driving the
/// shared memo to completion. Keep the same future and wait for its wakeup so imperative
/// toggles apply to the active context, even on first use.
fn context_slot_sync() -> Option<Arc<ContextSlot>> {
    Context::current()?;
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut cx = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(context::once(init_context_slot));
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(slot) => return Some(slot),
            Poll::Pending => {
                #[cfg(test)]
                tests::record_pending_poll();
                thread::park();
            }
        }
    }
}

async fn current_context_id_async() -> Option<u64> {
    context_slot_async().await.map(|slot| slot.id)
}

#[derive(Clone)]
enum AuthSlot {
    Static(Option<Arc<dyn Any + Send + Sync>>),
    Live(Arc<dyn ErasedResolver>),
}

#[derive(Clone, Default)]
struct ScopeState {
    /// The `ContextSlot::id` active when this scope was established (`None` outside any
    /// `laravel::Context`). A scope is only visible while the active `Context` matches its origin,
    /// preventing outer test/request/application scopes from leaking into nested requests or
    /// applications.
    origin_context: Option<u64>,
    auth_slots: BTreeMap<TypeId, AuthSlot>,
    guest_all: bool,
    custom_resolvers: BTreeMap<TypeId, Arc<dyn ErasedResolver>>,
    stamping_all: Option<bool>,
    stamping_models: BTreeMap<TypeId, bool>,
}

tokio::task_local! {
    static SCOPE: ScopeState;
}

fn current_scope_for(ctx_id: Option<u64>) -> ScopeState {
    match SCOPE.try_with(Clone::clone) {
        Ok(state) if state.origin_context == ctx_id => state,
        _ => ScopeState {
            origin_context: ctx_id,
            ..ScopeState::default()
        },
    }
}

fn downcast_boxed<Id: StampId>(boxed: Box<dyn Any + Send + Sync>) -> laravel::Result<Id> {
    boxed.downcast::<Id>().map(|id| *id).map_err(|_| {
        laravel::Error::from(std::io::Error::other(format!(
            "userstamps resolver returned a value that did not match `{}`",
            type_name::<Id>()
        )))
    })
}

/// Entry point for resolving the current actor ID and controlling userstamping in async scopes.
///
/// Mirrors PHP's `Mattiverse\Userstamps\Userstamps` static facade (`resolveUsing`, `getUserId`)
/// alongside structured, concurrency-safe async scopes modeled after
/// `laravel::model::without_events`.
///
/// Scoped overrides are bound to the originating `laravel::Context` so outer scopes never leak
/// into nested requests, nested `Application::scope` calls, or queued jobs. Tasks spawned with
/// plain `tokio::spawn` do not inherit task-local actor bindings and must re-bind an actor
/// explicitly.
#[derive(Clone, Copy, Debug)]
pub struct Userstamps;

impl Userstamps {
    /// Runs `future` with `user_id` bound as the active authenticated user ID for type `Id`.
    ///
    /// Nested scopes within the same `Context` override outer scopes and restore the previous user
    /// when `future` completes. A custom resolver registered via [`Self::resolve_using`] or
    /// [`crate::UserstampsServiceProvider::resolve_using`] takes precedence over the authenticated
    /// user, matching PHP's `Userstamps::resolveUsing()`.
    pub async fn acting_as<Id, F>(user_id: Id, future: F) -> F::Output
    where
        Id: StampId,
        F: IntoFuture,
    {
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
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
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
        next.auth_slots.insert(
            TypeId::of::<Id>(),
            AuthSlot::Static(user_id.map(|id| Arc::new(id) as Arc<dyn Any + Send + Sync>)),
        );
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` as an unauthenticated guest (no authenticated user ID for any `Id` type),
    /// overriding any outer [`Self::acting_as`] or [`Self::with_auth`] scope within the same
    /// `Context`.
    pub async fn guest<F: IntoFuture>(future: F) -> F::Output {
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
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
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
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
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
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
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
        next.custom_resolvers
            .insert(TypeId::of::<Id>(), async_resolver::<Id, F, RFut>(resolver));
        SCOPE.scope(next, future.into_future()).await
    }

    /// Establishes a completely fresh HTTP-boundary scope containing ONLY `user_id` for `Id`,
    /// discarding any outer task-local auth slots, custom resolvers, or suppression flags.
    pub(crate) async fn run_in_fresh_http_scope<Id, F>(user_id: Option<Id>, future: F) -> F::Output
    where
        Id: StampId,
        F: IntoFuture,
    {
        let ctx_id = current_context_id_async().await;
        let mut fresh = ScopeState {
            origin_context: ctx_id,
            ..ScopeState::default()
        };
        fresh.auth_slots.insert(
            TypeId::of::<Id>(),
            AuthSlot::Static(user_id.map(|id| Arc::new(id) as Arc<dyn Any + Send + Sync>)),
        );
        SCOPE.scope(fresh, future.into_future()).await
    }

    /// Resolves the active user ID for type `Id` (`Userstamps::getUserId()` in PHP).
    ///
    /// Resolution precedence:
    /// 1. Active task-local custom resolver from [`Self::resolve_using`] or
    ///    [`Self::resolve_using_async`] (bound to the current `Context`).
    /// 2. Application-level custom resolver registered via
    ///    [`crate::UserstampsServiceProvider::resolve_using`] (when inside a [`Context`]).
    /// 3. Active task-local authenticated user from [`crate::UserstampsMiddleware`],
    ///    [`crate::UserstampsMiddlewareVia`], [`Self::with_auth`], [`Self::acting_as`],
    ///    [`Self::with_user`], or [`Self::guest`] (bound to the current `Context`).
    /// 4. `None` (unauthenticated).
    ///
    /// # Errors
    ///
    /// Propagates errors returned by an async custom resolver or [`Auth::id`].
    pub async fn get_user_id<Id: StampId>() -> laravel::Result<Option<Id>> {
        let type_id = TypeId::of::<Id>();
        let ctx_id = current_context_id_async().await;
        let scope = current_scope_for(ctx_id);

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

    /// Runs `future` with automatic userstamping disabled for all models within the current
    /// `Context`.
    pub async fn without_userstamping<F: IntoFuture>(future: F) -> F::Output {
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
        next.stamping_all = Some(false);
        next.stamping_models.clear();
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with automatic userstamping enabled for all models, overriding any outer
    /// [`Self::without_userstamping`] scope within the current `Context`.
    pub async fn with_userstamping<F: IntoFuture>(future: F) -> F::Output {
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
        next.stamping_all = Some(true);
        next.stamping_models.clear();
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with automatic userstamping disabled for model `M` within the current
    /// `Context`.
    pub async fn without_userstamping_for<M: Model, F: IntoFuture>(future: F) -> F::Output {
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
        next.stamping_models.insert(TypeId::of::<M>(), false);
        SCOPE.scope(next, future.into_future()).await
    }

    /// Runs `future` with automatic userstamping enabled for model `M`, overriding any outer
    /// suppression for `M` within the current `Context`.
    pub async fn with_userstamping_for<M: Model, F: IntoFuture>(future: F) -> F::Output {
        let ctx_id = current_context_id_async().await;
        let mut next = current_scope_for(ctx_id);
        next.stamping_models.insert(TypeId::of::<M>(), true);
        SCOPE.scope(next, future.into_future()).await
    }

    /// Disables userstamping for model type `M` in the current [`Context`].
    ///
    /// Stored in non-serialized in-memory context memos, so it never propagates to queued jobs
    /// and clears automatically when the current request, command, job, or `Application::scope`
    /// ends. Does nothing when called outside a Laravel [`Context`].
    pub fn stop_userstamping_for<M: Model>() {
        if let Some(slot) = context_slot_sync() {
            lock_set(&slot.stopped_models).insert(TypeId::of::<M>());
        }
    }

    /// Re-enables userstamping for model type `M` in the current [`Context`].
    pub fn start_userstamping_for<M: Model>() {
        if let Some(slot) = context_slot_sync() {
            lock_set(&slot.stopped_models).remove(&TypeId::of::<M>());
        }
    }

    /// Returns whether userstamping is currently enabled for model type `M`.
    #[must_use]
    pub fn is_userstamping_for<M: Model>() -> bool {
        let slot = context_slot_sync();
        let scope = current_scope_for(slot.as_ref().map(|slot| slot.id));
        if let Some(&flag) = scope.stamping_models.get(&TypeId::of::<M>()) {
            return flag;
        }
        if let Some(flag) = scope.stamping_all {
            return flag;
        }
        if let Some(slot) = slot
            && lock_set(&slot.stopped_models).contains(&TypeId::of::<M>())
        {
            return false;
        }
        true
    }

    pub(crate) fn stop_instance<M: Model>(connection: &str, key_repr: &str) {
        if let Some(slot) = context_slot_sync() {
            lock_set(&slot.stopped_instances).insert((
                TypeId::of::<M>(),
                connection.to_owned(),
                key_repr.to_owned(),
            ));
        }
    }

    pub(crate) fn start_instance<M: Model>(connection: &str, key_repr: &str) {
        if let Some(slot) = context_slot_sync() {
            lock_set(&slot.stopped_instances).remove(&(
                TypeId::of::<M>(),
                connection.to_owned(),
                key_repr.to_owned(),
            ));
        }
    }

    pub(crate) fn is_instance_userstamping<M: Model>(connection: &str, key_repr: &str) -> bool {
        let slot = context_slot_sync();
        let scope = current_scope_for(slot.as_ref().map(|slot| slot.id));
        if let Some(&flag) = scope.stamping_models.get(&TypeId::of::<M>()) {
            return flag;
        }
        if let Some(flag) = scope.stamping_all {
            return flag;
        }
        if let Some(slot) = slot {
            if lock_set(&slot.stopped_models).contains(&TypeId::of::<M>()) {
                return false;
            }
            if lock_set(&slot.stopped_instances).contains(&(
                TypeId::of::<M>(),
                connection.to_owned(),
                key_repr.to_owned(),
            )) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex as StdMutex, mpsc};
    use std::time::Duration;

    use laravel::Application;
    use laravel::model::model;
    use tokio::sync::oneshot;

    use super::*;

    struct InitGate {
        entered: oneshot::Sender<()>,
        release: oneshot::Receiver<()>,
    }

    static INIT_GATE: StdMutex<Option<InitGate>> = StdMutex::new(None);
    static PENDING_TX: StdMutex<Option<mpsc::Sender<std::thread::ThreadId>>> = StdMutex::new(None);

    pub(super) async fn maybe_pause_init() {
        let gate = INIT_GATE.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(gate) = gate {
            let _ = gate.entered.send(());
            let _ = gate.release.await;
        }
    }

    pub(super) fn record_pending_poll() {
        if let Some(tx) = PENDING_TX.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            let _ = tx.send(thread::current().id());
        }
    }

    struct ClearHooks;

    impl Drop for ClearHooks {
        fn drop(&mut self) {
            *INIT_GATE.lock().unwrap_or_else(PoisonError::into_inner) = None;
            *PENDING_TX.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    #[model]
    struct Item {
        id: i64,
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_first_use_applies_each_context_toggle() -> laravel::Result<()> {
        let _clear = ClearHooks;
        let app = Application::configure().create();

        Userstamps::without_userstamping(async {
            app.scope(async || {
                let context = Context::current().ok_or_else(|| std::io::Error::other("missing context"))?;

                let (entered_tx, entered_rx) = oneshot::channel();
                let (release_tx, release_rx) = oneshot::channel();
                let (pending_tx, pending_rx) = mpsc::channel();
                *PENDING_TX.lock().unwrap_or_else(PoisonError::into_inner) = Some(pending_tx);
                *INIT_GATE.lock().unwrap_or_else(PoisonError::into_inner) = Some(InitGate {
                    entered: entered_tx,
                    release: release_rx,
                });

                // Drive first-use initialization and hold it in Pending until both concurrent
                // imperative toggles individually park on the in-flight memo.
                let init_task = tokio::spawn(context.clone().scope(async move {
                    let _ = context_slot_async().await;
                }));
                entered_rx
                    .await
                    .map_err(|_| std::io::Error::other("initializer did not start"))?;

                let (inst_tid_tx, inst_tid_rx) = oneshot::channel();
                let inst_ctx = context.clone();
                let inst_stop = tokio::spawn(inst_ctx.scope(async move {
                    let _ = inst_tid_tx.send(thread::current().id());
                    Userstamps::stop_instance::<Item>("db", "0");
                }));
                let (model_tid_tx, model_tid_rx) = oneshot::channel();
                let model_ctx = context.clone();
                let model_stop = tokio::spawn(model_ctx.scope(async move {
                    let _ = model_tid_tx.send(thread::current().id());
                    Userstamps::stop_userstamping_for::<Item>();
                }));

                let inst_tid = inst_tid_rx
                    .await
                    .map_err(|_| std::io::Error::other("instance toggle did not start"))?;
                let model_tid = model_tid_rx
                    .await
                    .map_err(|_| std::io::Error::other("model toggle did not start"))?;
                assert_ne!(inst_tid, model_tid, "toggles must run on distinct worker threads");

                // Require a Pending acknowledgment from EACH toggle's thread (immune to spurious
                // thread::park wakeups on a single toggle).
                let mut seen = HashSet::new();
                while !(seen.contains(&inst_tid) && seen.contains(&model_tid)) {
                    let tid = pending_rx
                        .recv_timeout(Duration::from_secs(5))
                        .map_err(|_| std::io::Error::other("concurrent toggle did not observe Pending"))?;
                    seen.insert(tid);
                }

                let _ = release_tx.send(());
                init_task.await.map_err(std::io::Error::other)?;
                inst_stop.await.map_err(std::io::Error::other)?;
                model_stop.await.map_err(std::io::Error::other)?;

                // Both toggles applied despite first-use Pending contention.
                assert!(!Userstamps::is_userstamping_for::<Item>());
                assert!(!Userstamps::is_instance_userstamping::<Item>("db", "0"));

                // Re-enabling restores stamping inside app.scope, proving isolation from
                // the outer context-free `without_userstamping` scope.
                Userstamps::start_userstamping_for::<Item>();
                assert!(Userstamps::is_userstamping_for::<Item>());
                assert!(!Userstamps::is_instance_userstamping::<Item>("db", "0"));
                Userstamps::start_instance::<Item>("db", "0");
                assert!(Userstamps::is_instance_userstamping::<Item>("db", "0"));
                Ok::<_, laravel::Error>(())
            })
            .await?;

            // Outside app.scope, the outer context-free suppression still holds.
            assert!(!Userstamps::is_userstamping_for::<Item>());
            Ok(())
        })
        .await
    }
}
