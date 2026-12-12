//! Parity conformance tests replaying the PHP-generated fixtures against
//! `laravel-rust-userstamps-core`.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use laravel_rust_userstamps_core::{
    ActorResolver, ColumnConfig, MigrationColumnType, MigrationOp, MigrationSpec, StampRecord,
    UserstampsError, plan_bulk_delete, plan_bulk_update, validate_column_name,
};
use serde_json::Value;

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

fn model_config(model: &str) -> (ColumnConfig, bool) {
    match model {
        "standard" => (ColumnConfig::default(), false),
        "soft_deletes" | "uuid_soft_deletes" => (ColumnConfig::default(), true),
        "custom_columns" => (
            ColumnConfig::builder()
                .created_by("alt_created_by")
                .updated_by("alt_updated_by")
                .deleted_by("alt_deleted_by")
                .build()
                .unwrap(),
            true,
        ),
        "null_columns" => (ColumnConfig::disabled(), true),
        "null_created_only" => (
            ColumnConfig::builder().without_created_by().build().unwrap(),
            true,
        ),
        "null_updated_only" => (
            ColumnConfig::builder().without_updated_by().build().unwrap(),
            true,
        ),
        "null_deleted_only" => (
            ColumnConfig::builder().without_deleted_by().build().unwrap(),
            true,
        ),
        other => panic!("unknown fixture model `{other}`"),
    }
}

/// Represent either an integer or string user ID from JSON fixtures.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FixtureId {
    Int(i64),
    Str(String),
}

impl FixtureId {
    fn from_json(v: &Value) -> Option<Self> {
        match v {
            Value::Null => None,
            Value::Number(n) => Some(Self::Int(n.as_i64().unwrap())),
            Value::String(s) => Some(Self::Str(s.clone())),
            other => panic!("unexpected fixture ID value: {other}"),
        }
    }

    fn to_json(&self) -> Value {
        match self {
            Self::Int(n) => Value::from(*n),
            Self::Str(s) => Value::from(s.clone()),
        }
    }
}

fn stamp_map(record: &StampRecord<FixtureId>, model_kind: &str) -> BTreeMap<&'static str, Value> {
    let mut map = BTreeMap::new();
    map.insert("created_by", Value::Null);
    map.insert("updated_by", Value::Null);
    map.insert("deleted_by", Value::Null);
    if model_kind != "uuid_soft_deletes" {
        map.insert("alt_created_by", Value::Null);
        map.insert("alt_updated_by", Value::Null);
        map.insert("alt_deleted_by", Value::Null);
    }

    let put = |map: &mut BTreeMap<&'static str, Value>, col: Option<&str>, val: Option<&FixtureId>| {
        if let (Some(col), Some(val)) = (col, val) {
            match col {
                "created_by" => {
                    map.insert("created_by", val.to_json());
                }
                "updated_by" => {
                    map.insert("updated_by", val.to_json());
                }
                "deleted_by" => {
                    map.insert("deleted_by", val.to_json());
                }
                "alt_created_by" => {
                    map.insert("alt_created_by", val.to_json());
                }
                "alt_updated_by" => {
                    map.insert("alt_updated_by", val.to_json());
                }
                "alt_deleted_by" => {
                    map.insert("alt_deleted_by", val.to_json());
                }
                other => panic!("unexpected column `{other}`"),
            }
        }
    };

    put(&mut map, record.columns().created_by(), record.created_by());
    put(&mut map, record.columns().updated_by(), record.updated_by());
    put(&mut map, record.columns().deleted_by(), record.deleted_by());
    map
}

fn replay_lifecycle_case(case: &Value) {
    let id = case["id"].as_str().unwrap();
    let input = &case["in"];
    let expected = &case["out"];
    let model_kind = input["model"].as_str().unwrap();
    let (columns, uses_soft_deletes) = model_config(model_kind);

    assert_eq!(
        uses_soft_deletes,
        expected["using_soft_deletes"].as_bool().unwrap(),
        "case {id}: using_soft_deletes mismatch"
    );
    assert_eq!(
        columns.created_by(),
        expected["columns"]["created_by"].as_str(),
        "case {id}: created_by column mismatch"
    );
    assert_eq!(
        columns.updated_by(),
        expected["columns"]["updated_by"].as_str(),
        "case {id}: updated_by column mismatch"
    );
    assert_eq!(
        columns.deleted_by(),
        expected["columns"]["deleted_by"].as_str(),
        "case {id}: deleted_by column mismatch"
    );

    let mut auth_user: Option<FixtureId> = None;
    let mut resolver = ActorResolver::<FixtureId>::DefaultAuth;
    let mut record = StampRecord::<FixtureId>::new(columns, uses_soft_deletes);
    let mut current_bar = String::new();
    let expected_steps = expected["steps"].as_array().unwrap();
    let mut step_idx = 0usize;

    for step in input["steps"].as_array().unwrap() {
        let op = step["op"].as_str().unwrap();
        match op {
            "auth" => {
                auth_user = FixtureId::from_json(&step["user_id"]);
                continue;
            }
            "resolver" => {
                let mode = step.get("mode").and_then(Value::as_str).unwrap_or("value");
                resolver = match mode {
                    "clear" => ActorResolver::DefaultAuth,
                    "return_null" => ActorResolver::custom(None),
                    "value" => ActorResolver::custom(FixtureId::from_json(&step["value"])),
                    other => panic!("case {id}: unknown resolver mode `{other}`"),
                };
                continue;
            }
            _ => {}
        }

        let resolved = resolver.resolve(auth_user.as_ref());
        let exp = &expected_steps[step_idx];
        assert_eq!(
            exp["op"].as_str().unwrap(),
            op,
            "case {id}: step {step_idx} op mismatch"
        );

        match op {
            "create" | "create_stopped" => {
                current_bar = step["bar"].as_str().unwrap().to_owned();
                if op == "create_stopped" {
                    record.stop_userstamping();
                }
                if let Some(explicit) = step.get("explicit").and_then(Value::as_object) {
                    if let Some(col) = record.columns().created_by()
                        && let Some(v) = explicit.get(col)
                    {
                        record.set_created_by(FixtureId::from_json(v));
                    }
                    if let Some(col) = record.columns().updated_by()
                        && let Some(v) = explicit.get(col)
                    {
                        record.set_updated_by(FixtureId::from_json(v));
                    }
                }
                record.apply_create(resolved.as_ref());
            }
            "update" => {
                let next_bar = step["bar"].as_str().unwrap();
                let dirty = next_bar != current_bar;
                current_bar = next_bar.to_owned();
                record.apply_update(dirty, resolved.as_ref());
            }
            "stop_userstamping" => {
                record.stop_userstamping();
                assert_eq!(
                    record.is_userstamping(),
                    exp["is_userstamping"].as_bool().unwrap(),
                    "case {id}: step {step_idx} is_userstamping mismatch"
                );
                step_idx += 1;
                continue;
            }
            "start_userstamping" => {
                record.start_userstamping();
                assert_eq!(
                    record.is_userstamping(),
                    exp["is_userstamping"].as_bool().unwrap(),
                    "case {id}: step {step_idx} is_userstamping mismatch"
                );
                step_idx += 1;
                continue;
            }
            "delete" => {
                if let Some(explicit) = step.get("explicit_deleted_by")
                    && record.columns().deleted_by().is_some()
                {
                    record.set_deleted_by(FixtureId::from_json(explicit));
                }
                record.apply_delete(resolved.as_ref());
            }
            "restore" => {
                record.apply_restore(resolved.as_ref()).unwrap();
            }
            "force_delete" => {
                record.apply_force_delete(resolved.as_ref());
            }
            other => panic!("case {id}: unknown step op `{other}`"),
        }

        assert_eq!(
            record.is_userstamping(),
            exp["is_userstamping"].as_bool().unwrap(),
            "case {id}: step {step_idx} ({op}) is_userstamping mismatch"
        );
        assert_eq!(
            record.exists(),
            exp["exists_in_db"].as_bool().unwrap(),
            "case {id}: step {step_idx} ({op}) exists_in_db mismatch"
        );
        assert_eq!(
            record.is_trashed(),
            exp["trashed"].as_bool().unwrap(),
            "case {id}: step {step_idx} ({op}) trashed mismatch"
        );

        let actual_mem = stamp_map(&record, model_kind);
        let exp_mem = exp["memory"].as_object().unwrap();
        for (k, v) in &actual_mem {
            assert_eq!(
                v, &exp_mem[*k],
                "case {id}: step {step_idx} ({op}) memory.{k} mismatch"
            );
        }

        if record.exists() {
            let exp_db = exp["db"].as_object().unwrap();
            for (k, v) in &actual_mem {
                assert_eq!(
                    v, &exp_db[*k],
                    "case {id}: step {step_idx} ({op}) db.{k} mismatch"
                );
            }
        } else {
            assert!(
                exp["db"].is_null(),
                "case {id}: step {step_idx} ({op}) expected null db after delete"
            );
        }

        step_idx += 1;
    }
    assert_eq!(
        step_idx,
        expected_steps.len(),
        "case {id}: did not consume all expected steps"
    );
}

#[test]
fn lifecycle_fixtures_match_php() {
    let fixture = load_fixture("lifecycle.json");
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 22);
    for case in cases {
        replay_lifecycle_case(case);
    }
}

#[test]
fn columns_and_resolver_fixtures_match_php() {
    let fixture = load_fixture("columns-and-resolver.json");
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 10);
    for case in cases {
        replay_lifecycle_case(case);
    }
}

#[test]
fn query_scope_plans_match_php() {
    let fixture = load_fixture("query-scope.json");
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 9);

    for case in cases {
        let id = case["id"].as_str().unwrap();
        let input = &case["in"];
        let expected = &case["out"];
        let model_kind = input["model"].as_str().unwrap();
        let (columns, uses_soft_deletes) = model_config(model_kind);

        let mut rows: Vec<(String, StampRecord<FixtureId>)> = Vec::new();
        for seed in input["seed"].as_array().unwrap() {
            let auth = FixtureId::from_json(&seed["auth"]);
            let bar = seed["bar"].as_str().unwrap().to_owned();
            let mut rec = StampRecord::new(columns.clone(), uses_soft_deletes);
            rec.apply_create(auth.as_ref());
            rows.push((bar, rec));
        }

        let action = &input["action"];
        let auth = FixtureId::from_json(&action["auth"]);
        let resolver = match action.get("resolver") {
            Some(v) => ActorResolver::custom(FixtureId::from_json(v)),
            None => ActorResolver::DefaultAuth,
        };
        let resolved = resolver.resolve(auth.as_ref());
        let where_bar = action["where_bar"].as_str().unwrap();

        let mut affected = 0usize;
        match action["op"].as_str().unwrap() {
            "update_with_userstamps" => {
                let set_bar = action["set_bar"].as_str().unwrap();
                let stamp = plan_bulk_update(&columns, true, resolved.as_ref());
                for (bar, rec) in &mut rows {
                    if bar == where_bar && !rec.is_trashed() {
                        *bar = set_bar.to_owned();
                        if let Some((_, uid)) = &stamp {
                            rec.set_updated_by(Some(uid.clone()));
                        }
                        affected += 1;
                    }
                }
            }
            "delete_with_userstamps" => {
                let stamp = plan_bulk_delete(&columns, true, resolved.as_ref());
                for (bar, rec) in &mut rows {
                    if bar == where_bar && !rec.is_trashed() {
                        if let Some((_, uid)) = &stamp {
                            rec.set_deleted_by(Some(uid.clone()));
                        }
                        rec.apply_delete(None);
                        affected += 1;
                    }
                }
            }
            other => panic!("case {id}: unknown query action `{other}`"),
        }

        assert_eq!(
            affected as u64,
            expected["affected"].as_u64().unwrap(),
            "case {id}: affected count mismatch"
        );

        let exp_rows = expected["rows"].as_array().unwrap();
        assert_eq!(rows.len(), exp_rows.len(), "case {id}: row count mismatch");
        for (idx, ((bar, rec), exp_row)) in rows.iter().zip(exp_rows.iter()).enumerate() {
            assert_eq!(
                bar,
                exp_row["bar"].as_str().unwrap(),
                "case {id}: row {idx} bar mismatch"
            );
            assert_eq!(
                rec.is_trashed(),
                exp_row["trashed"].as_bool().unwrap(),
                "case {id}: row {idx} trashed mismatch"
            );
            let actual_map = stamp_map(rec, model_kind);
            for (col, val) in &actual_map {
                assert_eq!(val, &exp_row[*col], "case {id}: row {idx} column {col} mismatch");
            }
        }
    }
}

#[test]
fn migration_specs_match_php() {
    let fixture = load_fixture("migrations.json");
    let cases = fixture["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 8);

    for case in cases {
        let id = case["id"].as_str().unwrap();
        let input = &case["in"];
        let expected_cols = case["out"]["columns"].as_array().unwrap();

        let mut schema: Vec<(String, &'static str, bool)> = Vec::new();
        for op in input["create"].as_array().unwrap() {
            match op.as_str().unwrap() {
                "id" => schema.push(("id".to_owned(), "integer", false)),
                "uuid_id" => schema.push(("id".to_owned(), "varchar", false)),
                name => apply_migration_op(&mut schema, migration_op_for_name(name)),
            }
        }
        for op in input["alter"].as_array().unwrap() {
            apply_migration_op(&mut schema, migration_op_for_name(op.as_str().unwrap()));
        }

        assert_eq!(
            schema.len(),
            expected_cols.len(),
            "case {id}: column count mismatch"
        );
        for (actual, exp) in schema.iter().zip(expected_cols.iter()) {
            assert_eq!(
                actual.0,
                exp["name"].as_str().unwrap(),
                "case {id}: column name mismatch"
            );
            assert_eq!(
                actual.1,
                exp["type"].as_str().unwrap(),
                "case {id}: column {} type mismatch",
                actual.0
            );
            assert_eq!(
                actual.2,
                exp["nullable"].as_bool().unwrap(),
                "case {id}: column {} nullable mismatch",
                actual.0
            );
        }
    }
}

fn migration_op_for_name(name: &str) -> MigrationOp {
    match name {
        "userstamps" => MigrationSpec::userstamps(),
        "userstampSoftDeletes" => MigrationSpec::userstamp_soft_deletes(),
        "dropUserstamps" => MigrationSpec::drop_userstamps(),
        "dropUserstampSoftDeletes" => MigrationSpec::drop_userstamp_soft_deletes(),
        "userstampsUuid" => MigrationSpec::userstamps_uuid(),
        "userstampsUuidSoftDeletes" => MigrationSpec::userstamps_uuid_soft_deletes(),
        "dropUserstampsUuid" => MigrationSpec::drop_userstamps_uuid(),
        "dropUserstampsUuidSoftDeletes" => MigrationSpec::drop_userstamps_uuid_soft_deletes(),
        other => panic!("unknown migration op `{other}`"),
    }
}

fn apply_migration_op(schema: &mut Vec<(String, &'static str, bool)>, op: MigrationOp) {
    match op {
        MigrationOp::Add(cols) => {
            for col in cols {
                let sql_type = match col.column_type {
                    MigrationColumnType::UnsignedBigInteger => "integer",
                    MigrationColumnType::Uuid => "varchar",
                    _ => unreachable!(),
                };
                schema.push((col.name.into_owned(), sql_type, col.nullable));
            }
        }
        MigrationOp::Drop(names) => {
            schema.retain(|(col_name, _, _)| !names.iter().any(|drop| drop == col_name));
        }
        _ => unreachable!(),
    }
}

#[test]
fn column_name_validation_and_error_paths() {
    assert!(validate_column_name("created_by").is_ok());
    assert!(validate_column_name("_custom_col_1").is_ok());
    assert!(validate_column_name(&"a".repeat(64)).is_ok());

    assert!(matches!(
        validate_column_name(""),
        Err(UserstampsError::InvalidColumnName { .. })
    ));
    assert!(matches!(
        validate_column_name(&"a".repeat(65)),
        Err(UserstampsError::InvalidColumnName { .. })
    ));
    assert!(matches!(
        validate_column_name("9created_by"),
        Err(UserstampsError::InvalidColumnName { .. })
    ));
    assert!(matches!(
        validate_column_name("created_by; DROP TABLE users"),
        Err(UserstampsError::InvalidColumnName { .. })
    ));
    assert!(matches!(
        validate_column_name("created-by"),
        Err(UserstampsError::InvalidColumnName { .. })
    ));
    assert!(matches!(
        validate_column_name("created_by\0"),
        Err(UserstampsError::InvalidColumnName { .. })
    ));

    let err = ColumnConfig::builder()
        .created_by("bad name")
        .build()
        .unwrap_err();
    assert!(err.to_string().contains("bad name"));

    let mut standard = StampRecord::<i64>::new(ColumnConfig::default(), false);
    standard.apply_create(Some(&1));
    assert_eq!(
        standard.apply_restore(Some(&1)),
        Err(UserstampsError::SoftDeletesDisabled)
    );
}
