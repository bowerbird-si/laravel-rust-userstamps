//! End-to-end database integration and PHP parity tests for `laravel-rust-userstamps`.

#![allow(clippy::expect_used, clippy::unwrap_used, missing_docs)]

mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use laravel::Application;
use laravel::auth::{Auth, Authenticatable, Authenticate, Authenticated, RequestGuard, UserProvider, policy};
use laravel::db::{self, col, values};
use laravel::hash::PasswordHash;
use laravel::http::{Json, Request};
use laravel::model::{BelongsTo, create, model};
use laravel::queue::{Queueable, job};
use laravel::testing::MakesHttpRequests;
use laravel::time::Timestamp;
use laravel_rust_userstamps::{
    HasUserstamps as _, MigrationColumn, MigrationColumnType, MigrationOp, Userstamps,
    UserstampsBlueprintExt as _, UserstampsError, UserstampsMiddleware, UserstampsModelExt as _,
    UserstampsQueryExt as _, UserstampsServiceProvider, impl_userstamps,
};
use serde_json::{Value, json};
use support::Backend;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Synthetic models mirroring wildside/userstamps 4.0.0 test models
// ---------------------------------------------------------------------------

#[model(table = "users")]
pub struct User {
    pub id: i64,
    pub name: String,
}

impl Authenticatable for User {
    type Id = i64;

    fn auth_id(&self) -> Self::Id {
        self.id
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        None
    }

    fn remember_token(&self) -> Option<&str> {
        None
    }
}

pub struct TestUsers;

impl UserProvider for TestUsers {
    type User = User;

    async fn find(&self, id: &i64) -> laravel::Result<Option<User>> {
        User::find(*id).await
    }

    async fn find_for_login(&self, _: &str) -> laravel::Result<Option<User>> {
        Ok(None)
    }

    async fn update_password(&self, _: &User, _: &PasswordHash) -> laravel::Result<()> {
        Ok(())
    }

    async fn update_remember_token(&self, _: &User, _: &str) -> laravel::Result<()> {
        Ok(())
    }
}

#[model(table = "foos", hooks)]
pub struct StandardFoo {
    pub id: i64,
    pub bar: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
}
impl_userstamps!(StandardFoo, user_id = i64);

#[model(table = "foos", hooks)]
pub struct StandardWithDeletedByFoo {
    pub id: i64,
    pub bar: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
}
impl_userstamps!(
    StandardWithDeletedByFoo,
    user_id = i64,
    created_by = created_by,
    updated_by = updated_by,
    deleted_by = deleted_by,
    deleted_at = none,
);

#[model(table = "default_foos", hooks)]
pub struct DefaultColumnsFoo {
    pub id: i64,
    pub bar: String,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
}
impl_userstamps!(DefaultColumnsFoo, user_id = i64);

#[model(table = "foos", hooks)]
pub struct SoftDeletesFoo {
    pub id: i64,
    pub bar: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
    #[belongs_to(foreign_key = "created_by")]
    pub creator: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "updated_by")]
    pub editor: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "deleted_by")]
    pub destroyer: BelongsTo<Option<User>>,
}
impl_userstamps!(SoftDeletesFoo, user_id = i64, soft_deletes);

#[model(table = "foos", hooks)]
pub struct CustomColumnsFoo {
    pub id: i64,
    pub bar: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub alt_created_by: Option<i64>,
    pub alt_updated_by: Option<i64>,
    pub alt_deleted_by: Option<i64>,
    #[belongs_to(foreign_key = "alt_created_by")]
    pub creator: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "alt_updated_by")]
    pub editor: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "alt_deleted_by")]
    pub destroyer: BelongsTo<Option<User>>,
}
impl_userstamps!(
    CustomColumnsFoo,
    user_id = i64,
    created_by = alt_created_by,
    updated_by = alt_updated_by,
    deleted_by = alt_deleted_by,
    deleted_at = deleted_at,
);

#[model(table = "foos", hooks)]
pub struct NullColumnsFoo {
    pub id: i64,
    pub bar: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
}
impl_userstamps!(
    NullColumnsFoo,
    user_id = i64,
    created_by = none,
    updated_by = none,
    deleted_by = none,
    deleted_at = deleted_at,
);

#[model(table = "foos", hooks)]
pub struct NullCreatedOnlyFoo {
    pub id: i64,
    pub bar: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
}
impl_userstamps!(
    NullCreatedOnlyFoo,
    user_id = i64,
    created_by = none,
    updated_by = updated_by,
    deleted_by = deleted_by,
    deleted_at = deleted_at,
);

#[model(table = "foos", hooks)]
pub struct NullUpdatedOnlyFoo {
    pub id: i64,
    pub bar: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
}
impl_userstamps!(
    NullUpdatedOnlyFoo,
    user_id = i64,
    created_by = created_by,
    updated_by = none,
    deleted_by = deleted_by,
    deleted_at = deleted_at,
);

#[model(table = "foos", hooks)]
pub struct NullDeletedOnlyFoo {
    pub id: i64,
    pub bar: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub created_by: Option<i64>,
    pub updated_by: Option<i64>,
    pub deleted_by: Option<i64>,
}
impl_userstamps!(
    NullDeletedOnlyFoo,
    user_id = i64,
    created_by = created_by,
    updated_by = updated_by,
    deleted_by = none,
    deleted_at = deleted_at,
);

#[model(table = "uuid_foos", hooks)]
pub struct UuidSoftDeletesFoo {
    pub id: i64,
    pub bar: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub created_by: Option<Uuid>,
    pub updated_by: Option<Uuid>,
    pub deleted_by: Option<Uuid>,
}
impl_userstamps!(UuidSoftDeletesFoo, user_id = Uuid, soft_deletes);

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("conformance")
        .join("fixtures")
}

fn load_fixture(name: &str) -> Value {
    let path = fixtures_dir().join(name);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", path.display()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("failed to parse fixture {}: {e}", path.display()))
}

async fn reset_schema_and_users() {
    let conn = db::default_connection().unwrap();
    if conn.driver() == db::Driver::Sqlite {
        let _ = conn
            .query("DROP TRIGGER IF EXISTS foos_after_delete")
            .statement()
            .await;
    }
    for table in ["delete_audit", "default_foos", "uuid_foos", "foos", "users"] {
        conn.schema().drop_if_exists(table).await.unwrap();
    }

    conn.schema()
        .create("users", |table| {
            table.id();
            table.string("name");
        })
        .await
        .unwrap();

    conn.schema()
        .create("foos", |table| {
            table.id();
            table.string("bar");
            table.timestamps();
            table.soft_deletes();
            table.userstamps();
            table.userstamp_soft_deletes();
            table.userstamps_with("alt_created_by", "alt_updated_by").unwrap();
            table.userstamp_soft_deletes_with("alt_deleted_by").unwrap();
        })
        .await
        .unwrap();

    conn.schema()
        .create("default_foos", |table| {
            table.id();
            table.string("bar");
            table.soft_deletes();
            table.foreign_id("created_by").nullable().default(99);
            table.foreign_id("updated_by").nullable().default(99);
            table.foreign_id("deleted_by").nullable().default(99);
        })
        .await
        .unwrap();

    conn.schema()
        .create("delete_audit", |table| {
            table.id();
            table.foreign_id("row_id");
            table.foreign_id("deleted_by").nullable();
        })
        .await
        .unwrap();

    if conn.driver() == db::Driver::Sqlite {
        conn.query(
            "CREATE TRIGGER foos_after_delete AFTER DELETE ON foos \
             BEGIN INSERT INTO delete_audit (row_id, deleted_by) VALUES (OLD.id, OLD.deleted_by); END",
        )
        .statement()
        .await
        .unwrap();
    }

    conn.schema()
        .create("uuid_foos", |table| {
            table.id();
            table.string("bar");
            table.timestamps();
            table.soft_deletes();
            table.userstamps_uuid();
            table.userstamps_uuid_soft_deletes();
        })
        .await
        .unwrap();

    for (id, name) in [(1_i64, "User One"), (2, "User Two"), (3, "User Three")] {
        create!(User { id, name }).await.unwrap();
    }
}

#[derive(db::FromRow)]
struct DeleteAuditRow {
    row_id: i64,
    deleted_by: Option<i64>,
}

#[derive(db::FromRow)]
struct DefaultFooRow {
    bar: String,
    deleted_at: Option<Timestamp>,
    created_by: Option<i64>,
    updated_by: Option<i64>,
    deleted_by: Option<i64>,
}

async fn read_default_foo_db_row(id: i64) -> Option<BTreeMap<&'static str, Value>> {
    let row = db::table("default_foos")
        .select(["bar", "deleted_at", "created_by", "updated_by", "deleted_by"])
        .filter(col("id").eq(id))
        .first::<DefaultFooRow>()
        .await
        .unwrap()?;

    let mut map = BTreeMap::new();
    map.insert("bar", Value::from(row.bar));
    map.insert("trashed", Value::from(row.deleted_at.is_some()));
    map.insert("created_by", opt_i64_json(row.created_by));
    map.insert("updated_by", opt_i64_json(row.updated_by));
    map.insert("deleted_by", opt_i64_json(row.deleted_by));
    Some(map)
}

#[derive(db::FromRow)]
struct FooRow {
    bar: String,
    deleted_at: Option<Timestamp>,
    created_by: Option<i64>,
    updated_by: Option<i64>,
    deleted_by: Option<i64>,
    alt_created_by: Option<i64>,
    alt_updated_by: Option<i64>,
    alt_deleted_by: Option<i64>,
}

#[derive(db::FromRow)]
struct UuidFooRow {
    bar: String,
    deleted_at: Option<Timestamp>,
    created_by: Option<Uuid>,
    updated_by: Option<Uuid>,
    deleted_by: Option<Uuid>,
}

async fn read_foo_db_row(id: i64) -> Option<BTreeMap<&'static str, Value>> {
    let row = db::table("foos")
        .select([
            "bar",
            "deleted_at",
            "created_by",
            "updated_by",
            "deleted_by",
            "alt_created_by",
            "alt_updated_by",
            "alt_deleted_by",
        ])
        .filter(col("id").eq(id))
        .first::<FooRow>()
        .await
        .unwrap()?;

    let mut map = BTreeMap::new();
    map.insert("bar", Value::from(row.bar));
    map.insert("trashed", Value::from(row.deleted_at.is_some()));
    map.insert("created_by", opt_i64_json(row.created_by));
    map.insert("updated_by", opt_i64_json(row.updated_by));
    map.insert("deleted_by", opt_i64_json(row.deleted_by));
    map.insert("alt_created_by", opt_i64_json(row.alt_created_by));
    map.insert("alt_updated_by", opt_i64_json(row.alt_updated_by));
    map.insert("alt_deleted_by", opt_i64_json(row.alt_deleted_by));
    Some(map)
}

async fn read_uuid_foo_db_row(id: i64) -> Option<BTreeMap<&'static str, Value>> {
    let row = db::table("uuid_foos")
        .select(["bar", "deleted_at", "created_by", "updated_by", "deleted_by"])
        .filter(col("id").eq(id))
        .first::<UuidFooRow>()
        .await
        .unwrap()?;

    let mut map = BTreeMap::new();
    map.insert("bar", Value::from(row.bar));
    map.insert("trashed", Value::from(row.deleted_at.is_some()));
    map.insert("created_by", opt_uuid_json(row.created_by));
    map.insert("updated_by", opt_uuid_json(row.updated_by));
    map.insert("deleted_by", opt_uuid_json(row.deleted_by));
    Some(map)
}

fn opt_i64_json(v: Option<i64>) -> Value {
    v.map_or(Value::Null, Value::from)
}

fn opt_uuid_json(v: Option<Uuid>) -> Value {
    v.map_or(Value::Null, |u| Value::from(u.to_string()))
}

enum ActorMode<Id> {
    Auth(Option<Id>),
    Custom(Option<Id>),
}

async fn run_in_actor<Id, F>(mode: &ActorMode<Id>, fut: F) -> F::Output
where
    Id: laravel_rust_userstamps::StampId,
    F: IntoFuture,
{
    match mode {
        ActorMode::Auth(id) => Userstamps::with_user(id.clone(), fut).await,
        ActorMode::Custom(id) => {
            let captured = id.clone();
            Userstamps::resolve_using(move || captured.clone(), fut).await
        }
    }
}

macro_rules! replay_i64_model {
    (
        $id:expr,
        $model:ty,
        $steps:expr,
        $expected_steps:expr,
        $created_setter:ident,
        $updated_setter:ident,
        $is_custom:expr,
        $has_soft_deletes:expr
    ) => {{
        let mut actor: ActorMode<i64> = ActorMode::Auth(None);
        let mut instance: Option<$model> = None;
        let mut step_idx = 0usize;

        for step in $steps {
            let op = step["op"].as_str().unwrap();
            match op {
                "auth" => {
                    if !matches!(actor, ActorMode::Custom(_)) {
                        actor = ActorMode::Auth(step["user_id"].as_i64());
                    }
                    continue;
                }
                "resolver" => {
                    let mode = step.get("mode").and_then(Value::as_str).unwrap_or("value");
                    actor = match mode {
                        "clear" => ActorMode::Auth(None),
                        "return_null" => ActorMode::Custom(None),
                        "value" => ActorMode::Custom(step["value"].as_i64()),
                        other => panic!("case {}: unknown resolver mode `{other}`", $id),
                    };
                    continue;
                }
                "reload" => {
                    let pk = instance.as_ref().unwrap().id;
                    instance = Some(<$model>::find_or_fail(pk).await.unwrap());
                    continue;
                }
                _ => {}
            }

            let exp = &$expected_steps[step_idx];
            assert_eq!(exp["op"].as_str().unwrap(), op, "case {}: op mismatch", $id);

            match op {
                "create" => {
                    let bar = step["bar"].as_str().unwrap().to_owned();
                    let mut builder = <$model>::create().bar(bar);
                    if let Some(explicit) = step.get("explicit").and_then(Value::as_object) {
                        if let Some(v) = explicit.get(stringify!($created_setter)).and_then(Value::as_i64) {
                            builder = builder.$created_setter(v);
                        }
                        if let Some(v) = explicit.get(stringify!($updated_setter)).and_then(Value::as_i64) {
                            builder = builder.$updated_setter(v);
                        }
                    }
                    instance = Some(run_in_actor(&actor, builder).await.unwrap());
                }
                "create_stopped" => {
                    let bar = step["bar"].as_str().unwrap().to_owned();
                    let created =
                        Userstamps::without_userstamping(run_in_actor(&actor, <$model>::create().bar(bar)))
                            .await
                            .unwrap();
                    created.stop_userstamping();
                    instance = Some(created);
                }
                "update" => {
                    let bar = step["bar"].as_str().unwrap().to_owned();
                    let m = instance.as_mut().unwrap();
                    run_in_actor(&actor, m.update().bar(bar)).await.unwrap();
                }
                "stop_userstamping" => {
                    let m = instance.as_mut().unwrap();
                    m.stop_userstamping();
                    assert_eq!(
                        m.is_userstamping(),
                        exp["is_userstamping"].as_bool().unwrap(),
                        "case {}: step {step_idx} is_userstamping mismatch",
                        $id
                    );
                    step_idx += 1;
                    continue;
                }
                "start_userstamping" => {
                    let m = instance.as_mut().unwrap();
                    m.start_userstamping();
                    assert_eq!(
                        m.is_userstamping(),
                        exp["is_userstamping"].as_bool().unwrap(),
                        "case {}: step {step_idx} is_userstamping mismatch",
                        $id
                    );
                    step_idx += 1;
                    continue;
                }
                "delete" => {
                    let m = instance.as_mut().unwrap();
                    if let Some(v) = step.get("explicit_deleted_by").and_then(Value::as_i64) {
                        m.set_deleted_by_value(Some(v));
                    }
                    if $has_soft_deletes {
                        run_in_actor(&actor, m.soft_delete()).await.unwrap();
                    } else {
                        run_in_actor(&actor, m.force_delete()).await.unwrap();
                    }
                }
                "restore" => {
                    let m = instance.as_mut().unwrap();
                    run_in_actor(&actor, m.restore()).await.unwrap();
                }
                "force_delete" => {
                    let m = instance.as_mut().unwrap();
                    run_in_actor(&actor, m.force_delete()).await.unwrap();
                }
                other => panic!("case {}: unknown op `{other}`", $id),
            }

            let m = instance.as_ref().unwrap();
            assert_eq!(
                m.is_userstamping(),
                exp["is_userstamping"].as_bool().unwrap(),
                "case {}: step {step_idx} ({op}) is_userstamping mismatch",
                $id
            );
            assert_eq!(
                m.is_trashed(),
                exp["trashed"].as_bool().unwrap(),
                "case {}: step {step_idx} ({op}) in-memory trashed mismatch",
                $id
            );
            let db_row = read_foo_db_row(m.id).await;
            assert_eq!(
                db_row.is_some(),
                exp["exists_in_db"].as_bool().unwrap(),
                "case {}: step {step_idx} ({op}) exists_in_db mismatch",
                $id
            );
            if op == "force_delete"
                && let Some(trigger_del) = exp.get("trigger_deleted_by")
            {
                let audit = db::table("delete_audit")
                    .select(["row_id", "deleted_by"])
                    .filter(col("row_id").eq(m.id))
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    opt_i64_json(audit.deleted_by),
                    *trigger_del,
                    "case {}: step {step_idx} trigger_deleted_by mismatch",
                    $id
                );
            }

            // Check in-memory active columns
            let exp_mem = exp["memory"].as_object().unwrap();
            if $is_custom {
                assert_eq!(
                    opt_i64_json(m.created_by_value().copied()),
                    exp_mem["alt_created_by"],
                    "case {}: step {step_idx} ({op}) memory alt_created_by mismatch",
                    $id
                );
                assert_eq!(
                    opt_i64_json(m.updated_by_value().copied()),
                    exp_mem["alt_updated_by"],
                    "case {}: step {step_idx} ({op}) memory alt_updated_by mismatch",
                    $id
                );
                assert_eq!(
                    opt_i64_json(m.deleted_by_value().copied()),
                    exp_mem["alt_deleted_by"],
                    "case {}: step {step_idx} ({op}) memory alt_deleted_by mismatch",
                    $id
                );
            } else {
                assert_eq!(
                    opt_i64_json(m.created_by_value().copied()),
                    exp_mem["created_by"],
                    "case {}: step {step_idx} ({op}) memory created_by mismatch",
                    $id
                );
                assert_eq!(
                    opt_i64_json(m.updated_by_value().copied()),
                    exp_mem["updated_by"],
                    "case {}: step {step_idx} ({op}) memory updated_by mismatch",
                    $id
                );
                assert_eq!(
                    opt_i64_json(m.deleted_by_value().copied()),
                    exp_mem["deleted_by"],
                    "case {}: step {step_idx} ({op}) memory deleted_by mismatch",
                    $id
                );
            }

            if let Some(db_row) = db_row {
                let exp_db = exp["db"].as_object().unwrap();
                for (k, v) in &db_row {
                    assert_eq!(
                        v, &exp_db[*k],
                        "case {}: step {step_idx} ({op}) db.{k} mismatch",
                        $id
                    );
                }
            } else {
                assert!(
                    exp["db"].is_null(),
                    "case {}: step {step_idx} ({op}) expected null db",
                    $id
                );
            }

            step_idx += 1;
        }
        assert_eq!(step_idx, $expected_steps.len(), "case {}: step count", $id);
    }};
}

async fn replay_lifecycle_fixture_case_on_db(case: &Value) {
    reset_schema_and_users().await;
    let id = case["id"].as_str().unwrap();
    let input = &case["in"];
    let expected = &case["out"];
    let model = input["model"].as_str().unwrap();
    let steps = input["steps"].as_array().unwrap();
    let expected_steps = expected["steps"].as_array().unwrap();

    match model {
        "standard" => {
            assert_eq!(
                StandardFoo::using_soft_deletes(),
                expected["using_soft_deletes"].as_bool().unwrap()
            );
            assert_eq!(
                StandardFoo::created_by_column_name(),
                expected["columns"]["created_by"].as_str()
            );
            assert_eq!(
                StandardFoo::updated_by_column_name(),
                expected["columns"]["updated_by"].as_str()
            );
            // Note: StandardFoo does not use soft deletes so deleted_by column is None on the Rust model,
            // while PHP's getDeletedByColumn() still returns 'deleted_by' even without SoftDeletes.
            replay_i64_model!(
                id,
                StandardFoo,
                steps,
                expected_steps,
                created_by,
                updated_by,
                false,
                false
            );
        }
        "soft_deletes" => {
            assert_eq!(
                SoftDeletesFoo::using_soft_deletes(),
                expected["using_soft_deletes"].as_bool().unwrap()
            );
            assert_eq!(
                SoftDeletesFoo::created_by_column_name(),
                expected["columns"]["created_by"].as_str()
            );
            assert_eq!(
                SoftDeletesFoo::updated_by_column_name(),
                expected["columns"]["updated_by"].as_str()
            );
            assert_eq!(
                SoftDeletesFoo::deleted_by_column_name(),
                expected["columns"]["deleted_by"].as_str()
            );
            replay_i64_model!(
                id,
                SoftDeletesFoo,
                steps,
                expected_steps,
                created_by,
                updated_by,
                false,
                true
            );
        }
        "custom_columns" => {
            assert_eq!(
                CustomColumnsFoo::created_by_column_name(),
                expected["columns"]["created_by"].as_str()
            );
            assert_eq!(
                CustomColumnsFoo::updated_by_column_name(),
                expected["columns"]["updated_by"].as_str()
            );
            assert_eq!(
                CustomColumnsFoo::deleted_by_column_name(),
                expected["columns"]["deleted_by"].as_str()
            );
            replay_i64_model!(
                id,
                CustomColumnsFoo,
                steps,
                expected_steps,
                alt_created_by,
                alt_updated_by,
                true,
                true
            );
        }
        "null_columns" => {
            assert_eq!(NullColumnsFoo::created_by_column_name(), None);
            assert_eq!(NullColumnsFoo::updated_by_column_name(), None);
            assert_eq!(NullColumnsFoo::deleted_by_column_name(), None);
            replay_i64_model!(
                id,
                NullColumnsFoo,
                steps,
                expected_steps,
                created_by,
                updated_by,
                false,
                true
            );
        }
        "null_created_only" => {
            assert_eq!(NullCreatedOnlyFoo::created_by_column_name(), None);
            assert_eq!(NullCreatedOnlyFoo::updated_by_column_name(), Some("updated_by"));
            assert_eq!(NullCreatedOnlyFoo::deleted_by_column_name(), Some("deleted_by"));
            replay_i64_model!(
                id,
                NullCreatedOnlyFoo,
                steps,
                expected_steps,
                created_by,
                updated_by,
                false,
                true
            );
        }
        "null_updated_only" => {
            assert_eq!(NullUpdatedOnlyFoo::created_by_column_name(), Some("created_by"));
            assert_eq!(NullUpdatedOnlyFoo::updated_by_column_name(), None);
            assert_eq!(NullUpdatedOnlyFoo::deleted_by_column_name(), Some("deleted_by"));
            replay_i64_model!(
                id,
                NullUpdatedOnlyFoo,
                steps,
                expected_steps,
                created_by,
                updated_by,
                false,
                true
            );
        }
        "null_deleted_only" => {
            assert_eq!(NullDeletedOnlyFoo::created_by_column_name(), Some("created_by"));
            assert_eq!(NullDeletedOnlyFoo::updated_by_column_name(), Some("updated_by"));
            assert_eq!(NullDeletedOnlyFoo::deleted_by_column_name(), None);
            replay_i64_model!(
                id,
                NullDeletedOnlyFoo,
                steps,
                expected_steps,
                created_by,
                updated_by,
                false,
                true
            );
        }
        "uuid_soft_deletes" => {
            let mut actor: ActorMode<Uuid> = ActorMode::Auth(None);
            let mut instance: Option<UuidSoftDeletesFoo> = None;
            let mut step_idx = 0usize;

            for step in steps {
                let op = step["op"].as_str().unwrap();
                if op == "resolver" {
                    let v = step["value"].as_str().map(|s| Uuid::parse_str(s).unwrap());
                    actor = ActorMode::Custom(v);
                    continue;
                }
                let exp = &expected_steps[step_idx];
                match op {
                    "create" => {
                        let bar = step["bar"].as_str().unwrap().to_owned();
                        instance = Some(
                            run_in_actor(&actor, UuidSoftDeletesFoo::create().bar(bar))
                                .await
                                .unwrap(),
                        );
                    }
                    "update" => {
                        let bar = step["bar"].as_str().unwrap().to_owned();
                        let m = instance.as_mut().unwrap();
                        run_in_actor(&actor, m.update().bar(bar)).await.unwrap();
                    }
                    "delete" => {
                        let m = instance.as_mut().unwrap();
                        run_in_actor(&actor, m.soft_delete()).await.unwrap();
                    }
                    "restore" => {
                        let m = instance.as_mut().unwrap();
                        run_in_actor(&actor, m.restore()).await.unwrap();
                    }
                    other => panic!("case {id}: unexpected uuid op `{other}`"),
                }

                let m = instance.as_ref().unwrap();
                let db_row = read_uuid_foo_db_row(m.id).await.unwrap();
                let exp_db = exp["db"].as_object().unwrap();
                for (k, v) in &db_row {
                    assert_eq!(
                        v, &exp_db[*k],
                        "case {id}: step {step_idx} ({op}) uuid db.{k} mismatch"
                    );
                }
                step_idx += 1;
            }
            assert_eq!(step_idx, expected_steps.len(), "case {id}: step count");
        }
        "defaults" => {
            let mut actor: ActorMode<i64> = ActorMode::Auth(None);
            let mut step_idx = 0usize;
            for step in steps {
                let op = step["op"].as_str().unwrap();
                if op == "auth" {
                    actor = ActorMode::Auth(step["user_id"].as_i64());
                    continue;
                }
                let exp = &expected_steps[step_idx];
                assert_eq!(op, "create", "case {id}: expected create on defaults model");
                let bar = step["bar"].as_str().unwrap().to_owned();
                let created = run_in_actor(&actor, DefaultColumnsFoo::create().bar(bar))
                    .await
                    .unwrap();
                assert_eq!(
                    opt_i64_json(created.created_by),
                    exp["memory"]["created_by"],
                    "case {id}: memory created_by"
                );
                assert_eq!(
                    opt_i64_json(created.updated_by),
                    exp["memory"]["updated_by"],
                    "case {id}: memory updated_by"
                );
                let db_row = read_default_foo_db_row(created.id).await.unwrap();
                let exp_db = exp["db"].as_object().unwrap();
                for (k, v) in &db_row {
                    assert_eq!(v, &exp_db[*k], "case {id}: default_foos db.{k} mismatch");
                }
                step_idx += 1;
            }
            assert_eq!(step_idx, expected_steps.len(), "case {id}: step count");
        }
        other => panic!("case {id}: unknown model `{other}`"),
    }
}

// ---------------------------------------------------------------------------
// PHP Parity DB Integration Tests (SQLite)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn db_lifecycle_fixtures_match_php() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            let fixture = load_fixture("lifecycle.json");
            let cases = fixture["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 25);
            for case in cases {
                app.scope(async || replay_lifecycle_fixture_case_on_db(case).await)
                    .await;
            }
        })
        .await;
}

#[tokio::test]
async fn db_columns_and_resolver_fixtures_match_php() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            let fixture = load_fixture("columns-and-resolver.json");
            let cases = fixture["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 10);
            for case in cases {
                app.scope(async || replay_lifecycle_fixture_case_on_db(case).await)
                    .await;
            }
        })
        .await;
}

#[tokio::test]
async fn db_relations_fixtures_match_php() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            let fixture = load_fixture("relations.json");
            let cases = fixture["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 6);

            for case in cases {
                let id = case["id"].as_str().unwrap();
                let input = &case["in"];
                let expected = &case["out"];
                let model = input["model"].as_str().unwrap();

                app.scope(async || {
                    reset_schema_and_users().await;
                    let mut auth_id: Option<i64> = None;

                    let assert_user = |actual: Option<&User>, exp: &Value, label: &str| match exp {
                        Value::Null => assert!(
                            actual.is_none(),
                            "case {id}: expected null {label}, got {actual:?}"
                        ),
                        Value::Object(obj) => {
                            let user = actual
                                .unwrap_or_else(|| panic!("case {id}: expected {label} user, got None"));
                            assert_eq!(user.id, obj["id"].as_i64().unwrap(), "case {id}: {label}.id");
                            assert_eq!(
                                user.name,
                                obj["name"].as_str().unwrap(),
                                "case {id}: {label}.name"
                            );
                        }
                        other => panic!("case {id}: unexpected {label} fixture {other}"),
                    };

                    if model == "soft_deletes" {
                        let mut m: Option<SoftDeletesFoo> = None;
                        for step in input["steps"].as_array().unwrap() {
                            match step["op"].as_str().unwrap() {
                                "auth" => auth_id = step["user_id"].as_i64(),
                                "create" => {
                                    let bar = step["bar"].as_str().unwrap().to_owned();
                                    m = Some(
                                        Userstamps::with_user(auth_id, create!(SoftDeletesFoo { bar }))
                                            .await
                                            .unwrap(),
                                    );
                                }
                                "update" => {
                                    let bar = step["bar"].as_str().unwrap().to_owned();
                                    Userstamps::with_user(auth_id, m.as_mut().unwrap().update().bar(bar))
                                        .await
                                        .unwrap();
                                }
                                "delete" => {
                                    Userstamps::with_user(auth_id, m.as_mut().unwrap().soft_delete())
                                        .await
                                        .unwrap();
                                }
                                "restore" => {
                                    Userstamps::with_user(auth_id, m.as_mut().unwrap().restore())
                                        .await
                                        .unwrap();
                                }
                                other => panic!("case {id}: unexpected op `{other}`"),
                            }
                        }

                        let pk = m.unwrap().id;
                        // 1) Eager-loaded native BelongsTo relations
                        let loaded = SoftDeletesFoo::query()
                            .with((
                                SoftDeletesFoo::creator,
                                SoftDeletesFoo::editor,
                                SoftDeletesFoo::destroyer,
                            ))
                            .find_or_fail(pk)
                            .await
                            .unwrap();
                        assert_user(loaded.creator.as_ref(), &expected["creator"], "creator(eager)");
                        assert_user(loaded.editor.as_ref(), &expected["editor"], "editor(eager)");
                        assert_user(
                            loaded.destroyer.as_ref(),
                            &expected["destroyer"],
                            "destroyer(eager)",
                        );

                        // 2) Trait lookup helpers (`find_creator`, `find_editor`, `find_destroyer`)
                        let c: Option<User> = loaded.find_creator().await.unwrap();
                        let e: Option<User> = loaded.find_editor().await.unwrap();
                        let d: Option<User> = loaded.find_destroyer().await.unwrap();
                        assert_user(c.as_ref(), &expected["creator"], "creator(helper)");
                        assert_user(e.as_ref(), &expected["editor"], "editor(helper)");
                        assert_user(d.as_ref(), &expected["destroyer"], "destroyer(helper)");

                        // 3) Query builders (`creator_query`, `editor_query`, `destroyer_query`)
                        let cq: Option<User> = loaded.creator_query::<User>().unwrap().first().await.unwrap();
                        let eq: Option<User> = loaded.editor_query::<User>().unwrap().first().await.unwrap();
                        let dq: Option<User> =
                            loaded.destroyer_query::<User>().unwrap().first().await.unwrap();
                        assert_user(cq.as_ref(), &expected["creator"], "creator(query)");
                        assert_user(eq.as_ref(), &expected["editor"], "editor(query)");
                        assert_user(dq.as_ref(), &expected["destroyer"], "destroyer(query)");
                    } else if model == "custom_columns" {
                        let mut m: Option<CustomColumnsFoo> = None;
                        for step in input["steps"].as_array().unwrap() {
                            match step["op"].as_str().unwrap() {
                                "auth" => auth_id = step["user_id"].as_i64(),
                                "create" => {
                                    let bar = step["bar"].as_str().unwrap().to_owned();
                                    m = Some(
                                        Userstamps::with_user(auth_id, create!(CustomColumnsFoo { bar }))
                                            .await
                                            .unwrap(),
                                    );
                                }
                                "update" => {
                                    let bar = step["bar"].as_str().unwrap().to_owned();
                                    Userstamps::with_user(auth_id, m.as_mut().unwrap().update().bar(bar))
                                        .await
                                        .unwrap();
                                }
                                "delete" => {
                                    Userstamps::with_user(auth_id, m.as_mut().unwrap().soft_delete())
                                        .await
                                        .unwrap();
                                }
                                other => panic!("case {id}: unexpected op `{other}`"),
                            }
                        }

                        let pk = m.unwrap().id;
                        let loaded = CustomColumnsFoo::query()
                            .with((
                                CustomColumnsFoo::creator,
                                CustomColumnsFoo::editor,
                                CustomColumnsFoo::destroyer,
                            ))
                            .find_or_fail(pk)
                            .await
                            .unwrap();
                        assert_user(loaded.creator.as_ref(), &expected["creator"], "creator");
                        assert_user(loaded.editor.as_ref(), &expected["editor"], "editor");
                        assert_user(loaded.destroyer.as_ref(), &expected["destroyer"], "destroyer");

                        let c: Option<User> = loaded.find_creator().await.unwrap();
                        let e: Option<User> = loaded.find_editor().await.unwrap();
                        let d: Option<User> = loaded.find_destroyer().await.unwrap();
                        assert_user(c.as_ref(), &expected["creator"], "creator(helper)");
                        assert_user(e.as_ref(), &expected["editor"], "editor(helper)");
                        assert_user(d.as_ref(), &expected["destroyer"], "destroyer(helper)");
                    } else {
                        panic!("case {id}: unexpected relations model `{model}`");
                    }
                })
                .await;
            }
        })
        .await;
}

#[tokio::test]
async fn db_query_scope_fixtures_match_php() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            let fixture = load_fixture("query-scope.json");
            let cases = fixture["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 11);

            for case in cases {
                let id = case["id"].as_str().unwrap();
                let input = &case["in"];
                let expected = &case["out"];
                let model = input["model"].as_str().unwrap();

                app.scope(async || {
                    reset_schema_and_users().await;

                    for seed in input["seed"].as_array().unwrap() {
                        let auth = seed["auth"].as_i64();
                        let bar = seed["bar"].as_str().unwrap().to_owned();
                        match model {
                            "standard" => {
                                Userstamps::with_user(auth, create!(StandardWithDeletedByFoo { bar }))
                                    .await
                                    .unwrap();
                            }
                            "soft_deletes" => {
                                let mut created =
                                    Userstamps::with_user(auth, create!(SoftDeletesFoo { bar }))
                                        .await
                                        .unwrap();
                                if let Some(del_auth) = seed.get("soft_delete_as") {
                                    assert!(
                                        Userstamps::with_user(del_auth.as_i64(), created.soft_delete())
                                            .await
                                            .unwrap()
                                    );
                                }
                            }
                            "custom_columns" => {
                                Userstamps::with_user(auth, create!(CustomColumnsFoo { bar }))
                                    .await
                                    .unwrap();
                            }
                            other => panic!("case {id}: unknown model `{other}`"),
                        }
                    }

                    let action = &input["action"];
                    let actor = match action.get("resolver") {
                        Some(v) => ActorMode::Custom(v.as_i64()),
                        None => ActorMode::Auth(action["auth"].as_i64()),
                    };
                    let where_bar = action["where_bar"].as_str().unwrap().to_owned();
                    let scope = action.get("scope").and_then(Value::as_str).unwrap_or("default");

                    let affected = match (model, action["op"].as_str().unwrap()) {
                        ("standard", "update_with_userstamps") => {
                            let set_bar = action["set_bar"].as_str().unwrap().to_owned();
                            run_in_actor(
                                &actor,
                                StandardWithDeletedByFoo::query()
                                    .filter(StandardWithDeletedByFoo::bar.eq(where_bar))
                                    .update_with_userstamps(values! { bar: set_bar }),
                            )
                            .await
                            .unwrap()
                        }
                        ("standard", "delete_with_userstamps") => run_in_actor(
                            &actor,
                            StandardWithDeletedByFoo::query()
                                .filter(StandardWithDeletedByFoo::bar.eq(where_bar))
                                .delete_with_userstamps(),
                        )
                        .await
                        .unwrap(),
                        ("custom_columns", "update_with_userstamps") => {
                            let set_bar = action["set_bar"].as_str().unwrap().to_owned();
                            run_in_actor(
                                &actor,
                                CustomColumnsFoo::query()
                                    .without_trashed()
                                    .filter(CustomColumnsFoo::bar.eq(where_bar))
                                    .update_with_userstamps(values! { bar: set_bar }),
                            )
                            .await
                            .unwrap()
                        }
                        ("soft_deletes", "delete_with_userstamps") => {
                            let query = match scope {
                                "default" => SoftDeletesFoo::query().without_trashed(),
                                "with_trashed" => SoftDeletesFoo::query(),
                                "only_trashed" => SoftDeletesFoo::query().only_trashed(),
                                other => panic!("case {id}: unknown scope `{other}`"),
                            };
                            run_in_actor(
                                &actor,
                                query
                                    .filter(SoftDeletesFoo::bar.eq(where_bar))
                                    .delete_with_userstamps(),
                            )
                            .await
                            .unwrap()
                        }
                        ("custom_columns", "delete_with_userstamps") => {
                            let query = match scope {
                                "default" => CustomColumnsFoo::query().without_trashed(),
                                "with_trashed" => CustomColumnsFoo::query(),
                                "only_trashed" => CustomColumnsFoo::query().only_trashed(),
                                other => panic!("case {id}: unknown scope `{other}`"),
                            };
                            run_in_actor(
                                &actor,
                                query
                                    .filter(CustomColumnsFoo::bar.eq(where_bar))
                                    .delete_with_userstamps(),
                            )
                            .await
                            .unwrap()
                        }
                        (m, op) => panic!("case {id}: unexpected ({m}, {op})"),
                    };

                    assert_eq!(
                        affected,
                        expected["affected"].as_u64().unwrap(),
                        "case {id}: affected count mismatch"
                    );

                    let exp_rows = expected["rows"].as_array().unwrap();
                    let actual_count = db::table("foos").count().await.unwrap();
                    assert_eq!(
                        actual_count,
                        exp_rows.len() as u64,
                        "case {id}: remaining row count"
                    );
                    for exp_row in exp_rows {
                        let row_id = exp_row["id"].as_i64().unwrap();
                        let actual = read_foo_db_row(row_id).await.unwrap();
                        for (k, v) in &actual {
                            assert_eq!(v, &exp_row[*k], "case {id}: row {row_id} column {k} mismatch");
                        }
                    }

                    if let Some(exp_audit) = expected.get("delete_audit").and_then(Value::as_array) {
                        let actual_audit = db::table("delete_audit")
                            .select(["row_id", "deleted_by"])
                            .order_by("id")
                            .get::<DeleteAuditRow>()
                            .await
                            .unwrap();
                        assert_eq!(actual_audit.len(), exp_audit.len(), "case {id}: delete_audit len");
                        for (actual, exp_entry) in actual_audit.iter().zip(exp_audit.iter()) {
                            assert_eq!(
                                actual.row_id,
                                exp_entry["row_id"].as_i64().unwrap(),
                                "case {id}: delete_audit.row_id"
                            );
                            assert_eq!(
                                opt_i64_json(actual.deleted_by),
                                exp_entry["deleted_by"],
                                "case {id}: delete_audit.deleted_by"
                            );
                        }
                    }
                })
                .await;
            }
        })
        .await;
}

#[tokio::test]
async fn db_migration_fixtures_match_php() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            let fixture = load_fixture("migrations.json");
            let cases = fixture["cases"].as_array().unwrap();
            assert_eq!(cases.len(), 8);

            for case in cases {
                let id = case["id"].as_str().unwrap();
                let input = &case["in"];
                let expected_cols = case["out"]["columns"].as_array().unwrap();

                app.scope(async || {
                    let conn = db::default_connection().unwrap();
                    conn.schema().drop_if_exists("migration_target").await.unwrap();

                    let create_ops: Vec<String> = input["create"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_str().unwrap().to_owned())
                        .collect();
                    conn.schema()
                        .create("migration_target", |table| {
                            for op in &create_ops {
                                match op.as_str() {
                                    "id" => {
                                        table.id();
                                    }
                                    "uuid_id" => {
                                        table.uuid("id").primary();
                                    }
                                    "userstamps" => table.userstamps(),
                                    "userstampSoftDeletes" => table.userstamp_soft_deletes(),
                                    "userstampsUuid" => table.userstamps_uuid(),
                                    "userstampsUuidSoftDeletes" => {
                                        table.userstamps_uuid_soft_deletes();
                                    }
                                    other => panic!("case {id}: unknown create op `{other}`"),
                                }
                            }
                        })
                        .await
                        .unwrap();

                    let alter_ops: Vec<String> = input["alter"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_str().unwrap().to_owned())
                        .collect();
                    if !alter_ops.is_empty() {
                        conn.schema()
                            .alter("migration_target", |table| {
                                for op in &alter_ops {
                                    match op.as_str() {
                                        "dropUserstamps" => table.drop_userstamps(),
                                        "dropUserstampSoftDeletes" => {
                                            table.drop_userstamp_soft_deletes();
                                        }
                                        "dropUserstampsUuid" => table.drop_userstamps_uuid(),
                                        "dropUserstampsUuidSoftDeletes" => {
                                            table.drop_userstamps_uuid_soft_deletes();
                                        }
                                        other => panic!("case {id}: unknown alter op `{other}`"),
                                    }
                                }
                            })
                            .await
                            .unwrap();
                    }

                    let actual_cols = conn.schema().columns("migration_target").await.unwrap();
                    assert_eq!(
                        actual_cols.len(),
                        expected_cols.len(),
                        "case {id}: column count mismatch"
                    );
                    for (actual, exp) in actual_cols.iter().zip(expected_cols.iter()) {
                        assert_eq!(
                            actual.name,
                            exp["name"].as_str().unwrap(),
                            "case {id}: column name mismatch"
                        );
                        assert_eq!(
                            actual.nullable,
                            exp["nullable"].as_bool().unwrap(),
                            "case {id}: column {} nullable mismatch",
                            actual.name
                        );
                        // Verify SQLite storage affinity matches PHP's integer vs text/varchar UUID column type.
                        let actual_type = actual.type_name.to_ascii_lowercase();
                        match exp["type"].as_str().unwrap() {
                            "integer" => assert!(
                                actual_type.contains("int"),
                                "case {id}: column {} expected integer type, got `{actual_type}`",
                                actual.name
                            ),
                            "varchar" => assert!(
                                actual_type.contains("char") || actual_type.contains("text"),
                                "case {id}: column {} expected text/varchar UUID type, got `{actual_type}`",
                                actual.name
                            ),
                            other => panic!("case {id}: unexpected expected type `{other}`"),
                        }
                    }

                    // Directly constructed invalid MigrationOp is rejected by apply_userstamps_migration.
                    let invalid_op = MigrationOp::Drop(vec!["bad col; DROP TABLE users".into()]);
                    conn.schema()
                        .alter("migration_target", |table| {
                            assert!(matches!(
                                table.apply_userstamps_migration(&invalid_op),
                                Err(UserstampsError::InvalidColumnName { .. })
                            ));
                            assert!(matches!(
                                MigrationColumn::new(
                                    "1invalid",
                                    MigrationColumnType::UnsignedBigInteger,
                                    true,
                                ),
                                Err(UserstampsError::InvalidColumnName { .. })
                            ));
                        })
                        .await
                        .unwrap();
                })
                .await;
            }
        })
        .await;
}

// ---------------------------------------------------------------------------
// HTTP Middleware, Live Auth, ServiceProvider Isolation, Scoped Controls
// ---------------------------------------------------------------------------

#[tokio::test]
async fn http_middleware_and_live_auth_stamping() {
    let builder = Application::configure()
        .with_config(|config, _| {
            config.app.key = Some("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_owned());
        })
        .with_services(|app| {
            app.instance(TestUsers);
        })
        .with_auth(|auth, _| {
            auth.session::<TestUsers>();
        })
        .with_routing(|routes, _| {
            routes.web(|web| {
                web.middleware(UserstampsMiddleware::<User>::new()).group(|web| {
                    web.post("/web/posts", || async {
                        let post = create!(SoftDeletesFoo { bar: "from-web" }).await?;
                        Ok::<_, laravel::Error>(Json(json!({
                            "id": post.id,
                            "created_by": post.created_by,
                            "updated_by": post.updated_by,
                        })))
                    });
                    web.post("/web/login-then-create", |auth: Auth<User>| async move {
                        let user = User::find_or_fail(2_i64).await?;
                        auth.login(&user).await?;
                        let post = Userstamps::with_auth(auth.clone(), async {
                            create!(SoftDeletesFoo { bar: "after-login" }).await
                        })
                        .await?;
                        auth.logout().await?;
                        let resolved_after_logout =
                            Userstamps::with_auth(auth.clone(), Userstamps::get_user_id::<i64>()).await?;
                        let mut post = post;
                        Userstamps::with_auth(auth, async { post.update().bar("after-logout").await })
                            .await?;
                        Ok::<_, laravel::Error>(Json(json!({
                            "created_by": post.created_by,
                            "updated_by": post.updated_by,
                            "resolved_after_logout": resolved_after_logout,
                        })))
                    });
                });
            });
            // Stateless API route with no session: middleware treats it as guest without failing.
            routes.api(|api| {
                api.middleware(UserstampsMiddleware::<User>::new()).group(|api| {
                    api.post("/public/posts", |_req: Request| async {
                        let post = create!(SoftDeletesFoo { bar: "from-public" }).await?;
                        Ok::<_, laravel::Error>(Json(json!({
                            "created_by": post.created_by,
                            "updated_by": post.updated_by,
                        })))
                    });
                });
            });
        });

    Backend::Sqlite
        .run(builder, |app| async move {
            app.scope(async || reset_schema_and_users().await).await;
            let user_one = app.scope(async || User::find_or_fail(1_i64).await.unwrap()).await;

            // 1. Authenticated request via middleware stamps created_by and updated_by
            let res = app.post("/web/posts").acting_as(&user_one).await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], json!(1));
            assert_eq!(body["updated_by"], json!(1));

            // 2. Guest request on web route leaves columns null
            let res = app.post("/web/posts").await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], Value::Null);
            assert_eq!(body["updated_by"], Value::Null);

            // 3. Stateless public route without session runs cleanly as guest
            let res = app.post("/api/public/posts").await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], Value::Null);
            assert_eq!(body["updated_by"], Value::Null);

            // 4. Live Auth<User> scope reflects login and logout inside one handler
            let res = app.post("/web/login-then-create").await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], json!(2));
            assert_eq!(body["updated_by"], json!(2));
            assert_eq!(body["resolved_after_logout"], Value::Null);
        })
        .await;
}

// ---------------------------------------------------------------------------
// Security & Parity Gate Regression Tests
// ---------------------------------------------------------------------------

#[derive(Queueable)]
struct CreateInJob {
    actor_id: i64,
    bar: String,
}

#[job]
impl CreateInJob {
    async fn handle(self) -> laravel::Result<()> {
        assert!(Userstamps::is_userstamping_for::<SoftDeletesFoo>());
        let created = Userstamps::acting_as(self.actor_id, create!(SoftDeletesFoo { bar: self.bar })).await?;
        assert_eq!(created.created_by, Some(self.actor_id));
        assert_eq!(created.updated_by, Some(self.actor_id));
        Ok(())
    }
}

#[tokio::test]
async fn suppression_does_not_leak_into_queued_jobs() {
    let builder = Application::configure().with_config(|config, _| {
        config.queue.default = "sync".to_owned();
    });

    Backend::Sqlite
        .run(builder, |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;

                let existing = Userstamps::acting_as(1_i64, create!(SoftDeletesFoo { bar: "orig" }))
                    .await
                    .unwrap();
                existing.stop_userstamping();
                Userstamps::stop_userstamping_for::<SoftDeletesFoo>();
                assert!(!existing.is_userstamping());
                assert!(!Userstamps::is_userstamping_for::<SoftDeletesFoo>());

                // Dispatching a queued job while suppression is active must NOT serialize
                // suppression into the job payload or suppress writes in the worker context.
                laravel::queue::dispatch_sync(CreateInJob {
                    actor_id: 2,
                    bar: "from-job".to_owned(),
                })
                .await
                .unwrap();

                let job_row = SoftDeletesFoo::query()
                    .filter(SoftDeletesFoo::bar.eq("from-job"))
                    .first()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(job_row.created_by, Some(2));
                assert_eq!(job_row.updated_by, Some(2));

                // Suppression remains active in the originating context until resumed.
                assert!(!Userstamps::is_userstamping_for::<SoftDeletesFoo>());
                Userstamps::start_userstamping_for::<SoftDeletesFoo>();
                existing.start_userstamping();
                assert!(existing.is_userstamping());
            })
            .await;
        })
        .await;
}

#[derive(Clone)]
struct ApiClient {
    id: i64,
}

impl Authenticatable for ApiClient {
    type Id = i64;

    fn auth_id(&self) -> Self::Id {
        self.id
    }

    fn auth_password(&self) -> Option<&PasswordHash> {
        None
    }

    fn remember_token(&self) -> Option<&str> {
        None
    }
}

struct ApiClientGuard;

impl RequestGuard for ApiClientGuard {
    type User = ApiClient;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<ApiClient>> {
        Ok(request
            .bearer_token()
            .and_then(|token| token.strip_prefix("client-"))
            .and_then(|num| num.parse::<i64>().ok())
            .map(|id| ApiClient { id }))
    }
}

struct UserTokenGuard;

impl RequestGuard for UserTokenGuard {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(id) = request
            .bearer_token()
            .and_then(|token| token.strip_prefix("user-"))
            .and_then(|num| num.parse::<i64>().ok())
        else {
            return Ok(None);
        };
        User::find(id).await
    }
}

#[tokio::test]
async fn mixed_guard_route_stamps_only_route_guard() {
    let builder = Application::configure()
        .with_config(|config, _| {
            config.app.key = Some("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_owned());
        })
        .with_services(|app| {
            app.instance(TestUsers);
            app.instance(ApiClientGuard);
            app.instance(UserTokenGuard);
        })
        .with_auth(|auth, _| {
            auth.session::<TestUsers>();
        })
        .with_routing(|routes, _| {
            routes.web(|web| {
                // Outer web group uses session UserstampsMiddleware::<User>.
                web.middleware(UserstampsMiddleware::<User>::new()).group(|web| {
                    // Route authenticated by a DIFFERENT RequestGuard (ApiClientGuard) alongside
                    // an ambient browser session cookie for User(1).
                    web.middleware(Authenticate::via::<ApiClientGuard>())
                        .middleware(UserstampsMiddleware::via::<ApiClientGuard>())
                        .group(|mixed| {
                            mixed.post("/web/mixed-client", || async {
                                let post = create!(SoftDeletesFoo { bar: "mixed-client" }).await?;
                                Ok::<_, laravel::Error>(Json(json!({
                                    "created_by": post.created_by,
                                })))
                            });
                        });

                    // Route using UserTokenGuard (same type as session User) without Authenticate:
                    // missing bearer token must stamp NULL (never fall back to session User(1)).
                    web.middleware(UserstampsMiddleware::via::<UserTokenGuard>())
                        .group(|token_only| {
                            token_only.post("/web/token-only", || async {
                                let post = create!(SoftDeletesFoo { bar: "token-only" }).await?;
                                Ok::<_, laravel::Error>(Json(json!({
                                    "created_by": post.created_by,
                                })))
                            });
                        });
                });
            });

            // Stateless API routes: authenticated RequestGuard + mismatched middleware type.
            routes.api(|api| {
                api.middleware(Authenticate::via::<ApiClientGuard>())
                    .middleware(UserstampsMiddleware::via::<ApiClientGuard>())
                    .group(|g| {
                        g.post("/guard-ok", || async {
                            let post = create!(SoftDeletesFoo { bar: "api-guard" }).await?;
                            Ok::<_, laravel::Error>(Json(json!({
                                "created_by": post.created_by,
                            })))
                        });
                    });

                api.middleware(Authenticate::via::<ApiClientGuard>())
                    .middleware(UserstampsMiddleware::<User>::new())
                    .group(|g| {
                        g.post("/guard-mismatch", || async {
                            let post = create!(SoftDeletesFoo { bar: "api-mismatch" }).await?;
                            Ok::<_, laravel::Error>(Json(json!({
                                "created_by": post.created_by,
                            })))
                        });
                    });
            });
        });

    Backend::Sqlite
        .run(builder, |app| async move {
            app.scope(async || reset_schema_and_users().await).await;
            let session_user = app.scope(async || User::find_or_fail(1_i64).await.unwrap()).await;

            // 1. Mixed-guard web route: session has User(1), bearer token authenticates ApiClient(3).
            //    Must stamp 3 (ApiClient), NEVER 1 (session User).
            let res = app
                .post("/web/mixed-client")
                .acting_as(&session_user)
                .header("authorization", "Bearer client-3")
                .await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], json!(3));

            // 2. Token-only web route with ambient session User(1) and NO bearer token:
            //    UserstampsMiddleware::via::<UserTokenGuard>() must NOT fall back to session User(1).
            let res = app.post("/web/token-only").acting_as(&session_user).await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], Value::Null);

            // 3. Token-only web route with BOTH session User(1) AND bearer token for User(2):
            //    Must stamp 2 (the token guard), NEVER 1 (session).
            let res = app
                .post("/web/token-only")
                .acting_as(&session_user)
                .header("authorization", "Bearer user-2")
                .await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], json!(2));

            // 4. Stateless API route with Authenticate::via + UserstampsMiddleware::via:
            let res = app
                .post("/api/guard-ok")
                .header("authorization", "Bearer client-3")
                .await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], json!(3));

            // 5. Stateless API route where ApiClientGuard authenticated ApiClient(3) but
            //    UserstampsMiddleware::<User> watches User: maps to guest (None), never 500 or wrong user.
            let res = app
                .post("/api/guard-mismatch")
                .header("authorization", "Bearer client-3")
                .await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], Value::Null);
        })
        .await;
}

#[tokio::test]
async fn nested_request_and_app_scopes_are_isolated() {
    let builder_web = Application::configure()
        .with_config(|config, _| {
            config.app.key = Some("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_owned());
        })
        .with_services(|app| {
            app.instance(TestUsers);
        })
        .with_auth(|auth, _| {
            auth.session::<TestUsers>();
        })
        .with_providers(|providers| {
            providers.add(UserstampsServiceProvider::new().resolve_using(|| Some(2_i64)));
        })
        .with_routing(|routes, _| {
            routes.web(|web| {
                web.middleware(UserstampsMiddleware::<User>::new()).group(|web| {
                    web.post("/web/posts", || async {
                        let post = create!(SoftDeletesFoo { bar: "nested-http" }).await?;
                        Ok::<_, laravel::Error>(Json(json!({
                            "created_by": post.created_by,
                        })))
                    });
                });
            });
        });

    Backend::Sqlite
        .run(builder_web, |app| async move {
            app.scope(async || reset_schema_and_users().await).await;

            // Outer task-local custom resolver (999) MUST NOT override inner HTTP request or the
            // inner application's UserstampsServiceProvider resolver (2).
            let res = Userstamps::resolve_using(|| Some(999_i64), app.post("/web/posts")).await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(body["created_by"], json!(2));

            // Nested Application::scope inside an outer scope with a custom resolver (999) MUST
            // ignore the outer scope and use the inner application's own resolver (2).
            let inner_created_by = Userstamps::resolve_using(|| Some(999_i64), async {
                app.scope(async || {
                    let post = create!(SoftDeletesFoo { bar: "nested-app" }).await.unwrap();
                    post.created_by
                })
                .await
            })
            .await;
            assert_eq!(inner_created_by, Some(2));
        })
        .await;
}

#[tokio::test]
async fn bulk_hard_delete_uses_keys_selected_before_stamping() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;
                let target = create!(StandardWithDeletedByFoo { bar: "target" }).await.unwrap();
                let excluded = create!(StandardWithDeletedByFoo {
                    bar: "excluded",
                    deleted_by: 1_i64
                })
                .await
                .unwrap();

                let query =
                    StandardWithDeletedByFoo::query().filter(StandardWithDeletedByFoo::deleted_by.is_null());
                let count = Userstamps::acting_as(2_i64, query.delete_with_userstamps())
                    .await
                    .unwrap();

                assert_eq!(count, 1);
                assert!(StandardWithDeletedByFoo::find(target.id).await.unwrap().is_none());
                assert!(
                    StandardWithDeletedByFoo::find(excluded.id)
                        .await
                        .unwrap()
                        .is_some()
                );
                let audit = db::table("delete_audit")
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(audit.row_id, target.id);
                assert_eq!(audit.deleted_by, Some(2));
            })
            .await;
        })
        .await;
}

#[tokio::test]
async fn sqlite_bulk_hard_delete_counts_only_rows_actually_deleted() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;
                db::default_connection()
                    .unwrap()
                    .query(
                        "CREATE TRIGGER foos_skip_delete BEFORE DELETE ON foos \
                     WHEN OLD.bar = 'keep' BEGIN SELECT RAISE(IGNORE); END",
                    )
                    .statement()
                    .await
                    .unwrap();
                let kept = create!(StandardWithDeletedByFoo { bar: "keep" }).await.unwrap();
                let removed = create!(StandardWithDeletedByFoo { bar: "remove" }).await.unwrap();

                let query = StandardWithDeletedByFoo::query();
                let count = Userstamps::acting_as(2_i64, query.delete_with_userstamps())
                    .await
                    .unwrap();

                assert_eq!(count, 1);
                assert!(StandardWithDeletedByFoo::find(kept.id).await.unwrap().is_some());
                assert!(
                    StandardWithDeletedByFoo::find(removed.id)
                        .await
                        .unwrap()
                        .is_none()
                );
                let audit = db::table("delete_audit")
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(audit.row_id, removed.id);
                assert_eq!(audit.deleted_by, Some(2));

                // An AFTER DELETE trigger that reinserts a row with the same key must still
                // count the row directly deleted by DELETE ... RETURNING.
                db::default_connection()
                    .unwrap()
                    .query(
                        "CREATE TRIGGER foos_reinsert_on_delete AFTER DELETE ON foos \
                         WHEN OLD.bar = 'respawn' BEGIN \
                           INSERT INTO foos (id, bar, created_by, updated_by, deleted_by) \
                           VALUES (OLD.id, 'respawned', OLD.created_by, OLD.updated_by, NULL); \
                         END",
                    )
                    .statement()
                    .await
                    .unwrap();
                let respawn = create!(StandardWithDeletedByFoo { bar: "respawn" })
                    .await
                    .unwrap();
                let respawn_count = Userstamps::acting_as(
                    4_i64,
                    StandardWithDeletedByFoo::query()
                        .distinct()
                        .filter(StandardWithDeletedByFoo::id.eq(respawn.id))
                        .delete_with_userstamps(),
                )
                .await
                .unwrap();
                assert_eq!(respawn_count, 1);
                let respawned = StandardWithDeletedByFoo::find(respawn.id).await.unwrap().unwrap();
                assert_eq!(respawned.bar, "respawned");

                // Clauses that Laravel's `Builder<M>::delete()` rejects (UNION — bare or
                // filtered — and HAVING) must fail before mutating any rows.
                let p1 = create!(StandardWithDeletedByFoo { bar: "page-subquery" })
                    .await
                    .unwrap();
                let p2 = create!(StandardWithDeletedByFoo { bar: "page-subquery" })
                    .await
                    .unwrap();
                let p3 = create!(StandardWithDeletedByFoo { bar: "page-subquery" })
                    .await
                    .unwrap();

                assert!(
                    Userstamps::acting_as(
                        5_i64,
                        db::union([
                            StandardWithDeletedByFoo::query().filter(StandardWithDeletedByFoo::id.eq(p1.id)),
                            StandardWithDeletedByFoo::query().filter(StandardWithDeletedByFoo::id.eq(p2.id)),
                        ])
                        .delete_with_userstamps(),
                    )
                    .await
                    .is_err()
                );
                assert!(
                    Userstamps::acting_as(
                        5_i64,
                        db::union([
                            StandardWithDeletedByFoo::query().filter(StandardWithDeletedByFoo::id.eq(p1.id)),
                            StandardWithDeletedByFoo::query().filter(StandardWithDeletedByFoo::id.eq(p2.id)),
                        ])
                        .filter(StandardWithDeletedByFoo::bar.eq("page-subquery"))
                        .delete_with_userstamps(),
                    )
                    .await
                    .is_err()
                );
                assert!(
                    Userstamps::acting_as(
                        5_i64,
                        StandardWithDeletedByFoo::query()
                            .group_by([StandardWithDeletedByFoo::id])
                            .having(db::col("id").gt(0_i64))
                            .delete_with_userstamps(),
                    )
                    .await
                    .is_err()
                );
                assert!(StandardWithDeletedByFoo::find(p1.id).await.unwrap().is_some());
                assert!(StandardWithDeletedByFoo::find(p2.id).await.unwrap().is_some());
                assert!(StandardWithDeletedByFoo::find(p3.id).await.unwrap().is_some());

                // Ordered OFFSET 1 LIMIT 1 with `LEFT JOIN` and `.distinct()` succeeds and
                // applies OFFSET once, deleting only the middle row.
                let paged_count = Userstamps::acting_as(
                    6_i64,
                    StandardWithDeletedByFoo::query()
                        .left_join("users", db::col("users.id").eq(db::col("foos.created_by")))
                        .distinct()
                        .filter(StandardWithDeletedByFoo::bar.eq("page-subquery"))
                        .order_by(StandardWithDeletedByFoo::id.asc())
                        .offset(1)
                        .limit(1)
                        .delete_with_userstamps(),
                )
                .await
                .unwrap();
                assert_eq!(paged_count, 1);
                assert!(StandardWithDeletedByFoo::find(p1.id).await.unwrap().is_some());
                assert!(StandardWithDeletedByFoo::find(p2.id).await.unwrap().is_none());
                assert!(StandardWithDeletedByFoo::find(p3.id).await.unwrap().is_some());

                // A `WHERE ... IN (subquery)` filter combined with `GROUP BY ... HAVING` triggers
                // Laravel's wrapping rule; it must stamp `deleted_by` instead of executing an
                // unstamped delete.
                let sub_ids = StandardWithDeletedByFoo::query()
                    .filter(StandardWithDeletedByFoo::id.eq(p3.id))
                    .select_column(StandardWithDeletedByFoo::id);
                let having_sub_count = Userstamps::acting_as(
                    8_i64,
                    StandardWithDeletedByFoo::query()
                        .filter(StandardWithDeletedByFoo::id.is_in(sub_ids))
                        .group_by([StandardWithDeletedByFoo::id])
                        .having(db::col("id").gt(0_i64))
                        .delete_with_userstamps(),
                )
                .await
                .unwrap();
                assert_eq!(having_sub_count, 1);
                assert!(StandardWithDeletedByFoo::find(p3.id).await.unwrap().is_none());
                let p3_audit = db::table("delete_audit")
                    .filter(db::col("row_id").eq(p3.id))
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(p3_audit.deleted_by, Some(8));
            })
            .await;
        })
        .await;
}

#[tokio::test]
async fn sqlite_bulk_hard_delete_with_connection_override_uses_delete_returning() {
    let dir = tempfile::tempdir().unwrap();
    let secondary_url = format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("secondary.sqlite").display()
    );
    let mut secondary = laravel::config::database::ConnectionConfig::new(secondary_url);
    secondary.max_connections = 4;

    Backend::Sqlite
        .run(
            Application::configure().with_config(move |config, _| {
                config
                    .database
                    .connections
                    .insert("secondary".to_owned(), secondary);
            }),
            |app| async move {
                app.scope(async || {
                    reset_schema_and_users().await;
                    let default_row = create!(StandardWithDeletedByFoo { bar: "default-stay" })
                        .await
                        .unwrap();

                    let sec = db::connection("secondary").unwrap();
                    sec.query(
                        "CREATE TABLE foos (\
                             id INTEGER PRIMARY KEY AUTOINCREMENT,\
                             bar TEXT NOT NULL,\
                             created_by INTEGER NULL,\
                             updated_by INTEGER NULL,\
                             deleted_by INTEGER NULL,\
                             deleted_at TEXT NULL\
                         )",
                    )
                    .statement()
                    .await
                    .unwrap();
                    sec.query(
                        "CREATE TABLE delete_audit (\
                             id INTEGER PRIMARY KEY AUTOINCREMENT,\
                             row_id INTEGER NOT NULL,\
                             deleted_by INTEGER NULL\
                         )",
                    )
                    .statement()
                    .await
                    .unwrap();
                    sec.query(
                        "CREATE TRIGGER foos_audit_delete AFTER DELETE ON foos BEGIN \
                             INSERT INTO delete_audit (row_id, deleted_by) VALUES (OLD.id, OLD.deleted_by); \
                         END",
                    )
                    .statement()
                    .await
                    .unwrap();
                    sec.query(
                        "CREATE TRIGGER foos_reinsert_on_delete AFTER DELETE ON foos \
                         WHEN OLD.bar = 'respawn' BEGIN \
                           INSERT INTO foos (id, bar, created_by, updated_by, deleted_by) \
                           VALUES (OLD.id, 'respawned', OLD.created_by, OLD.updated_by, NULL); \
                         END",
                    )
                    .statement()
                    .await
                    .unwrap();
                    sec.query("INSERT INTO foos (id, bar) VALUES (42, 'respawn')")
                        .statement()
                        .await
                        .unwrap();

                    let count = Userstamps::acting_as(
                        7_i64,
                        StandardWithDeletedByFoo::query()
                            .connection("secondary")
                            .filter(StandardWithDeletedByFoo::id.eq(42_i64))
                            .delete_with_userstamps(),
                    )
                    .await
                    .unwrap();

                    assert_eq!(count, 1);
                    let audit = sec
                        .table("delete_audit")
                        .first::<DeleteAuditRow>()
                        .await
                        .unwrap()
                        .unwrap();
                    assert_eq!(audit.row_id, 42);
                    assert_eq!(audit.deleted_by, Some(7));
                    let respawned_bar: Option<String> = sec
                        .table("foos")
                        .filter(db::col("id").eq(42_i64))
                        .value("bar")
                        .await
                        .unwrap();
                    assert_eq!(respawned_bar.as_deref(), Some("respawned"));
                    assert!(
                        StandardWithDeletedByFoo::find(default_row.id)
                            .await
                            .unwrap()
                            .is_some()
                    );
                })
                .await;
            },
        )
        .await;
}

#[tokio::test]
async fn stale_soft_delete_and_restore_do_not_overwrite_stamps() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;

                // Two callers hold live copies of the same row.
                let mut copy_a = Userstamps::acting_as(1_i64, create!(SoftDeletesFoo { bar: "shared" }))
                    .await
                    .unwrap();
                let mut copy_b = SoftDeletesFoo::find_or_fail(copy_a.id).await.unwrap();

                // Caller A soft-deletes first -> succeeds and stamps deleted_by = 2.
                assert!(Userstamps::acting_as(2_i64, copy_a.soft_delete()).await.unwrap());
                assert_eq!(copy_a.deleted_by, Some(2));
                assert!(copy_a.is_trashed());

                // Caller B holds a stale copy -> returns Ok(false), does NOT overwrite DB
                // deleted_by = 2, and does NOT mutate copy_b's in-memory fields.
                assert!(!Userstamps::acting_as(3_i64, copy_b.soft_delete()).await.unwrap());
                assert_eq!(copy_b.deleted_by, None);
                assert!(!copy_b.is_trashed());

                let fresh = SoftDeletesFoo::find_or_fail(copy_a.id).await.unwrap();
                assert_eq!(fresh.deleted_by, Some(2));
                assert_eq!(fresh.updated_by, Some(1));

                // Restore succeeds once, then a stale second restore returns Ok(false) without
                // changing updated_by.
                assert!(Userstamps::acting_as(2_i64, copy_a.restore()).await.unwrap());
                assert_eq!(copy_a.deleted_by, None);
                assert_eq!(copy_a.updated_by, Some(2));

                assert!(!Userstamps::acting_as(3_i64, copy_a.restore()).await.unwrap());
                assert_eq!(copy_a.updated_by, Some(2));
                let after_noop_restore = SoftDeletesFoo::find_or_fail(copy_a.id).await.unwrap();
                assert_eq!(after_noop_restore.updated_by, Some(2));

                // Force delete on a stale trashed copy AFTER another caller restored the row:
                // DB has deleted_by = NULL, so force_delete MUST still stamp the current actor (3)
                // into the DB (visible to the AFTER DELETE trigger) despite stale in-memory deleted_by!
                let mut live = Userstamps::acting_as(1_i64, create!(SoftDeletesFoo { bar: "restored-race" }))
                    .await
                    .unwrap();
                assert!(Userstamps::acting_as(2_i64, live.soft_delete()).await.unwrap());
                let mut stale_trashed = live.clone();
                assert_eq!(stale_trashed.deleted_by, Some(2));
                assert!(Userstamps::acting_as(1_i64, live.restore()).await.unwrap());
                assert!(
                    Userstamps::acting_as(3_i64, stale_trashed.force_delete())
                        .await
                        .unwrap()
                );
                assert_eq!(stale_trashed.deleted_by, Some(3));
                let audit = db::table("delete_audit")
                    .select(["row_id", "deleted_by"])
                    .filter(col("row_id").eq(stale_trashed.id))
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(audit.deleted_by, Some(3));

                // Force delete on a live copy AFTER another caller already soft-deleted it:
                // DB already has deleted_by = 2, so conditional stamp affects 0 rows and in-memory
                // copy_b.deleted_by is NOT falsely overwritten with 3.
                let mut raced = Userstamps::acting_as(
                    1_i64,
                    create!(SoftDeletesFoo {
                        bar: "already-stamped"
                    }),
                )
                .await
                .unwrap();
                let mut stale_live = raced.clone();
                assert!(Userstamps::acting_as(2_i64, raced.soft_delete()).await.unwrap());
                assert!(
                    Userstamps::acting_as(3_i64, stale_live.force_delete())
                        .await
                        .unwrap()
                );
                assert_eq!(stale_live.deleted_by, None);
                let audit2 = db::table("delete_audit")
                    .select(["row_id", "deleted_by"])
                    .filter(col("row_id").eq(raced.id))
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(audit2.deleted_by, Some(2));

                // Preserve 0.1.0 contract: explicit `deleted_by` on a live (non-trashed) model
                // takes precedence over the scope actor when persisted `deleted_by` is NULL.
                let mut explicit_in_mem = create!(SoftDeletesFoo {
                    bar: "explicit-live-in-mem",
                })
                .await
                .unwrap();
                explicit_in_mem.deleted_by = Some(3);
                assert!(
                    Userstamps::acting_as(2_i64, explicit_in_mem.force_delete())
                        .await
                        .unwrap()
                );
                assert_eq!(explicit_in_mem.deleted_by, Some(3));
                let audit = db::table("delete_audit")
                    .filter(col("row_id").eq(explicit_in_mem.id))
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(audit.deleted_by, Some(3));

                // Explicit per-delete actor via `force_delete_with_actor` also takes precedence
                // over the scope actor when persisted `deleted_by` is NULL.
                let mut explicit_live = create!(SoftDeletesFoo { bar: "explicit-fd" }).await.unwrap();
                assert!(
                    Userstamps::acting_as(2_i64, explicit_live.force_delete_with_actor(3))
                        .await
                        .unwrap()
                );
                assert_eq!(explicit_live.deleted_by, Some(3));
                let audit3 = db::table("delete_audit")
                    .filter(col("row_id").eq(explicit_live.id))
                    .first::<DeleteAuditRow>()
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(audit3.deleted_by, Some(3));

                // Force delete succeeds once; second force delete on stale copy returns Ok(false)
                // without mutating memory.
                assert!(Userstamps::acting_as(2_i64, copy_a.force_delete()).await.unwrap());
                assert!(!Userstamps::acting_as(3_i64, copy_b.force_delete()).await.unwrap());
                assert_eq!(copy_b.deleted_by, None);
            })
            .await;
        })
        .await;
}

struct StatefulSingleUseGuard {
    calls: Arc<AtomicI64>,
}

impl RequestGuard for StatefulSingleUseGuard {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        if n > 0 {
            return Ok(None);
        }
        let Some(id) = request
            .bearer_token()
            .and_then(|t| t.strip_prefix("once-"))
            .and_then(|s| s.parse::<i64>().ok())
        else {
            return Ok(None);
        };
        // The outer middleware has cached session auth for the same user type.
        assert_eq!(request.user::<User>().await?.map(|user| user.id), Some(1));
        User::find(id).await
    }
}

struct StampPolicy;

#[policy]
impl StampPolicy {
    pub fn create(user: &User) -> bool {
        user.id == 3
    }
}

#[tokio::test]
async fn stateful_request_guard_evaluated_once_with_authenticate_via() {
    let calls_web = Arc::new(AtomicI64::new(0));
    let calls_web_ref = Arc::clone(&calls_web);

    let builder = Application::configure()
        .with_config(|config, _| {
            config.app.key = Some("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_owned());
        })
        .with_services(move |app| {
            app.instance(TestUsers);
            app.instance(StatefulSingleUseGuard {
                calls: Arc::clone(&calls_web_ref),
            });
        })
        .with_auth(|auth, _| {
            auth.session::<TestUsers>();
        })
        .with_routing(|routes, _| {
            routes.web(|web| {
                web.middleware(UserstampsMiddleware::<User>::new()).group(|web| {
                    web.middleware(UserstampsMiddleware::authenticate_via::<StatefulSingleUseGuard>())
                        .group(|protected| {
                            protected.post(
                                "/web/once",
                                |principal: Authenticated<User>, request: Request| async move {
                                    request.authorize(StampPolicy::create, ()).await?;
                                    let request_user = request.user::<User>().await?;
                                    let post = create!(SoftDeletesFoo { bar: "once" }).await?;
                                    Ok::<_, laravel::Error>(Json(json!({
                                        "created_by": post.created_by,
                                        "updated_by": post.updated_by,
                                        "request_user": request_user.map(|user| user.id),
                                        "authenticated": principal.id,
                                    })))
                                },
                            );
                        });
                });
            });
        });

    Backend::Sqlite
        .run(builder, |app| async move {
            app.scope(async || reset_schema_and_users().await).await;
            let session_user = app.scope(async || User::find_or_fail(1_i64).await.unwrap()).await;

            // Single-use guard succeeds on its 1st call, stamps 3 (never session user 1),
            // and is evaluated exactly once.
            let res = app
                .post("/web/once")
                .acting_as(&session_user)
                .header("authorization", "Bearer once-3")
                .await;
            res.assert_ok();
            let body: Value = res.json();
            assert_eq!(
                body,
                json!({"created_by": 3, "updated_by": 3, "request_user": 3, "authenticated": 3})
            );
            assert_eq!(calls_web.load(Ordering::SeqCst), 1);

            // Second request fails guard with 401 (never falls back to session user 1).
            let res2 = app
                .post("/web/once")
                .acting_as(&session_user)
                .header("authorization", "Bearer once-3")
                .await;
            res2.assert_status(401);
        })
        .await;
}

#[tokio::test]
async fn resolver_skipped_when_creation_stamps_explicit_and_single_eval_per_op() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;

                let calls = Arc::new(AtomicI64::new(0));
                let calls_ref = Arc::clone(&calls);

                Userstamps::resolve_using(
                    move || Some(calls_ref.fetch_add(1, Ordering::SeqCst) + 1),
                    async {
                        // 1. Both creation stamps explicit -> resolver MUST NOT be called (0 calls).
                        let explicit = SoftDeletesFoo::create()
                            .bar("explicit")
                            .created_by(1_i64)
                            .updated_by(2_i64)
                            .await
                            .unwrap();
                        assert_eq!(calls.load(Ordering::SeqCst), 0);
                        assert_eq!(explicit.created_by, Some(1));
                        assert_eq!(explicit.updated_by, Some(2));

                        // 2. Unfilled create -> resolver evaluated ONCE (both stamps get 1).
                        let mut auto = create!(SoftDeletesFoo { bar: "auto" }).await.unwrap();
                        assert_eq!(calls.load(Ordering::SeqCst), 1);
                        assert_eq!(auto.created_by, Some(1));
                        assert_eq!(auto.updated_by, Some(1));

                        // 3. Update -> resolver evaluated ONCE (updated_by gets 2).
                        auto.update().bar("auto-v2").await.unwrap();
                        assert_eq!(calls.load(Ordering::SeqCst), 2);
                        assert_eq!(auto.updated_by, Some(2));

                        // 4. Soft delete -> resolver evaluated ONCE (deleted_by gets 3).
                        assert!(auto.soft_delete().await.unwrap());
                        assert_eq!(calls.load(Ordering::SeqCst), 3);
                        assert_eq!(auto.deleted_by, Some(3));
                    },
                )
                .await;
            })
            .await;
        })
        .await;
}

#[tokio::test]
async fn service_provider_custom_resolver_and_app_isolation() {
    let counter = Arc::new(AtomicI64::new(10));
    let counter_clone = Arc::clone(&counter);

    let builder_a = Application::configure().with_providers(|providers| {
        providers.add(UserstampsServiceProvider::new().resolve_using(|| Some(2_i64)));
    });
    let builder_b = Application::configure().with_providers(move |providers| {
        providers.add(UserstampsServiceProvider::new().resolve_using_async(move || {
            let c = Arc::clone(&counter_clone);
            async move { Ok(Some(c.fetch_add(1, Ordering::SeqCst))) }
        }));
    });

    Backend::Sqlite
        .run(builder_a, |app_a| async move {
            app_a
                .scope(async || {
                    reset_schema_and_users().await;
                    // App resolver (2) overrides authenticated user (1)
                    let record = Userstamps::acting_as(1_i64, create!(SoftDeletesFoo { bar: "a" }))
                        .await
                        .unwrap();
                    assert_eq!(record.created_by, Some(2));
                    assert_eq!(record.updated_by, Some(2));

                    // Scoped resolve_using overrides app resolver
                    let record2 =
                        Userstamps::resolve_using(|| Some(3_i64), create!(SoftDeletesFoo { bar: "b" }))
                            .await
                            .unwrap();
                    assert_eq!(record2.created_by, Some(3));
                })
                .await;
        })
        .await;

    Backend::Sqlite
        .run(builder_b, |app_b| async move {
            app_b
                .scope(async || {
                    reset_schema_and_users().await;
                    let record = create!(SoftDeletesFoo { bar: "async" }).await.unwrap();
                    assert_eq!(record.created_by, Some(10));
                    assert_eq!(record.updated_by, Some(10));
                })
                .await;
        })
        .await;
}

#[tokio::test]
async fn updating_hook_keeps_the_editor_when_no_attributes_changed() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;
                let mut post = Userstamps::acting_as(1_i64, create!(StandardFoo { bar: "unchanged" }))
                    .await
                    .unwrap();

                // Exercise the hook even on framework versions that skip clean updates.
                let changes = laravel::model::Changes::between(post.clone(), post.clone());
                let update = laravel_rust_userstamps::updating(&mut post, &changes);
                Userstamps::acting_as(2_i64, update).await.unwrap();
                assert_eq!(post.updated_by, Some(1));
            })
            .await;
        })
        .await;
}

#[tokio::test]
async fn scoped_without_userstamping_and_per_instance_isolation() {
    Backend::Sqlite
        .run(Application::configure(), |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;

                // Per-instance isolation: stopping post1 does not stop post2
                let mut post1 = Userstamps::acting_as(1_i64, create!(SoftDeletesFoo { bar: "one" }))
                    .await
                    .unwrap();
                let mut post2 = Userstamps::acting_as(1_i64, create!(SoftDeletesFoo { bar: "two" }))
                    .await
                    .unwrap();

                post1.stop_userstamping();
                assert!(!post1.is_userstamping());
                assert!(post2.is_userstamping());

                Userstamps::acting_as(2_i64, async {
                    post1.update().bar("one-edited").await.unwrap();
                    post2.update().bar("two-edited").await.unwrap();
                })
                .await;

                assert_eq!(post1.updated_by, Some(1));
                assert_eq!(post2.updated_by, Some(2));

                // Re-enable post1
                post1.start_userstamping();
                assert!(post1.is_userstamping());
                Userstamps::acting_as(3_i64, post1.update().bar("one-resumed"))
                    .await
                    .unwrap();
                assert_eq!(post1.updated_by, Some(3));

                // Scoped without_userstamping_for::<SoftDeletesFoo> leaves StandardFoo active
                Userstamps::acting_as(
                    2_i64,
                    Userstamps::without_userstamping_for::<SoftDeletesFoo, _>(async {
                        let sd = create!(SoftDeletesFoo { bar: "suppressed" }).await.unwrap();
                        let std_foo = create!(StandardFoo { bar: "active" }).await.unwrap();
                        assert_eq!(sd.created_by, None);
                        assert_eq!(std_foo.created_by, Some(2));

                        // Inner with_userstamping_for re-enables SoftDeletesFoo
                        let sd2 =
                            Userstamps::with_userstamping_for::<SoftDeletesFoo, _>(create!(SoftDeletesFoo {
                                bar: "reenabled"
                            }))
                            .await
                            .unwrap();
                        assert_eq!(sd2.created_by, Some(2));
                    }),
                )
                .await;

                // soft_delete / restore on a non-soft-delete model returns an error
                let mut std_row = Userstamps::acting_as(1_i64, create!(StandardFoo { bar: "hard" }))
                    .await
                    .unwrap();
                assert!(std_row.soft_delete().await.is_err());
                assert!(std_row.restore().await.is_err());

                // Invalid custom migration column name returns UserstampsError::InvalidColumnName
                let conn = db::default_connection().unwrap();
                conn.schema()
                    .create("migration_target", |table| {
                        table.id();
                        assert!(matches!(
                            table.userstamps_with("bad col", "updated_by"),
                            Err(UserstampsError::InvalidColumnName { .. })
                        ));
                    })
                    .await
                    .unwrap();
            })
            .await;
        })
        .await;
}

// ---------------------------------------------------------------------------
// Cross-Database Integration Tests (PostgreSQL & MySQL in CI)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "postgres", feature = "mysql"))]
async fn run_cross_db_suite(backend: Backend) {
    backend
        .run(Application::configure(), |app| async move {
            app.scope(async || {
                reset_schema_and_users().await;

                // 1. Create, update, soft delete, restore, and relations
                let mut item = Userstamps::acting_as(1_i64, create!(SoftDeletesFoo { bar: "db" }))
                    .await
                    .unwrap();
                assert_eq!(item.created_by, Some(1));
                assert_eq!(item.updated_by, Some(1));

                Userstamps::acting_as(2_i64, item.update().bar("db-v2"))
                    .await
                    .unwrap();
                assert_eq!(item.created_by, Some(1));
                assert_eq!(item.updated_by, Some(2));

                Userstamps::acting_as(3_i64, item.soft_delete()).await.unwrap();
                assert_eq!(item.updated_by, Some(2));
                assert_eq!(item.deleted_by, Some(3));
                assert!(item.is_trashed());

                let loaded = SoftDeletesFoo::query()
                    .only_trashed()
                    .with((
                        SoftDeletesFoo::creator,
                        SoftDeletesFoo::editor,
                        SoftDeletesFoo::destroyer,
                    ))
                    .find_or_fail(item.id)
                    .await
                    .unwrap();
                assert_eq!(loaded.creator.as_ref().unwrap().id, 1);
                assert_eq!(loaded.editor.as_ref().unwrap().id, 2);
                assert_eq!(loaded.destroyer.as_ref().unwrap().id, 3);

                Userstamps::acting_as(1_i64, item.restore()).await.unwrap();
                assert_eq!(item.deleted_by, None);
                assert_eq!(item.updated_by, Some(1));
                assert!(!item.is_trashed());

                // 2. Bulk update_with_userstamps & delete_with_userstamps
                let updated = Userstamps::acting_as(
                    2_i64,
                    SoftDeletesFoo::query()
                        .without_trashed()
                        .filter(SoftDeletesFoo::id.eq(item.id))
                        .update_with_userstamps(values! { bar: "bulk" }),
                )
                .await
                .unwrap();
                assert_eq!(updated, 1);

                let deleted = Userstamps::acting_as(
                    3_i64,
                    SoftDeletesFoo::query()
                        .filter(SoftDeletesFoo::id.eq(item.id))
                        .delete_with_userstamps(),
                )
                .await
                .unwrap();
                assert_eq!(deleted, 1);

                let after_bulk = SoftDeletesFoo::find_or_fail(item.id).await.unwrap();
                assert_eq!(after_bulk.updated_by, Some(2));
                assert_eq!(after_bulk.deleted_by, Some(3));
                assert!(after_bulk.is_trashed());

                // 3. UUID columns
                let u1 = Uuid::parse_str("01900000-0000-7000-8000-000000000001").unwrap();
                let u2 = Uuid::parse_str("01900000-0000-7000-8000-000000000002").unwrap();
                let mut ufoo = Userstamps::acting_as(u1, create!(UuidSoftDeletesFoo { bar: "uuid" }))
                    .await
                    .unwrap();
                assert_eq!(ufoo.created_by, Some(u1));
                assert_eq!(ufoo.updated_by, Some(u1));
                Userstamps::acting_as(u2, ufoo.soft_delete()).await.unwrap();
                assert_eq!(ufoo.deleted_by, Some(u2));
                Userstamps::acting_as(u2, ufoo.restore()).await.unwrap();
                assert_eq!(ufoo.deleted_by, None);
                assert_eq!(ufoo.updated_by, Some(u2));

                // 4. Drop migration macros
                let conn = db::default_connection().unwrap();
                conn.schema().drop_if_exists("migration_target").await.unwrap();
                conn.schema()
                    .create("migration_target", |table| {
                        table.id();
                        table.userstamps();
                        table.userstamp_soft_deletes();
                    })
                    .await
                    .unwrap();
                conn.schema()
                    .alter("migration_target", |table| {
                        table.drop_userstamps();
                        table.drop_userstamp_soft_deletes();
                    })
                    .await
                    .unwrap();
                let cols = conn.schema().columns("migration_target").await.unwrap();
                assert_eq!(cols.len(), 1);
                assert_eq!(cols[0].name, "id");
            })
            .await;
        })
        .await;
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn cross_database_postgres_end_to_end() {
    run_cross_db_suite(Backend::Postgres).await;
}

#[cfg(feature = "mysql")]
#[tokio::test]
async fn cross_database_mysql_end_to_end() {
    run_cross_db_suite(Backend::Mysql).await;
}
