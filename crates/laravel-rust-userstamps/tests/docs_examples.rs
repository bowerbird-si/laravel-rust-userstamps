//! Compile and execution tests backing the snippets in `docs/cookbook.md` and `docs/home.toml`.

#![allow(clippy::expect_used, clippy::unwrap_used, missing_docs)]

use laravel::Application;
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, values};
use laravel::model::{BelongsTo, create, model};
use laravel::time::Timestamp;
use laravel_rust_userstamps::{
    Userstamps, UserstampsBlueprintExt as _, UserstampsModelExt as _, UserstampsQueryExt as _,
    UserstampsServiceProvider, impl_userstamps,
};
use uuid::Uuid;

#[model(table = "users")]
struct User {
    id: i64,
    name: String,
}

#[model(table = "posts", hooks)]
struct Post {
    id: i64,
    title: String,
    created_by: Option<i64>,
    updated_by: Option<i64>,
    deleted_by: Option<i64>,
    deleted_at: Option<Timestamp>,
    #[belongs_to(foreign_key = "created_by")]
    creator: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "updated_by")]
    editor: BelongsTo<Option<User>>,
    #[belongs_to(foreign_key = "deleted_by")]
    destroyer: BelongsTo<Option<User>>,
}

impl_userstamps!(Post, user_id = i64, soft_deletes);

#[model(table = "audit_docs", hooks)]
struct AuditDoc {
    id: i64,
    title: String,
    created_by: Option<Uuid>,
    updated_by: Option<Uuid>,
    deleted_by: Option<Uuid>,
    deleted_at: Option<Timestamp>,
}

impl_userstamps!(AuditDoc, user_id = Uuid, soft_deletes);

#[tokio::test]
async fn cookbook_recipes_compile_and_run() {
    let dir = tempfile::tempdir().unwrap();
    let db_url = format!(
        "sqlite://{}?mode=rwc",
        dir.path().join("cookbook.sqlite").display()
    );
    let service_actor = Uuid::parse_str("01900000-0000-7000-8000-000000000099").unwrap();

    let app = Application::configure()
        .with_config(move |config, _| {
            config.database.default = "sqlite".to_owned();
            config
                .database
                .connections
                .insert("sqlite".to_owned(), ConnectionConfig::new(db_url));
        })
        .with_providers(move |providers| {
            providers.add(UserstampsServiceProvider::new().resolve_using(move || Some(service_actor)));
        })
        .create();

    app.scope(async || {
        let conn = db::default_connection().unwrap();
        conn.schema()
            .create("users", |table| {
                table.id();
                table.string("name");
            })
            .await
            .unwrap();
        conn.schema()
            .create("posts", |table| {
                table.id();
                table.string("title");
                table.timestamps();
                table.soft_deletes();
                table.userstamps();
                table.userstamp_soft_deletes();
            })
            .await
            .unwrap();
        conn.schema()
            .create("audit_docs", |table| {
                table.id();
                table.string("title");
                table.timestamps();
                table.soft_deletes();
                table.userstamps_uuid();
                table.userstamps_uuid_soft_deletes();
            })
            .await
            .unwrap();

        let author = create!(User { name: "User One" }).await.unwrap();
        let moderator = create!(User { name: "User Two" }).await.unwrap();
        let admin = create!(User { name: "User Three" }).await.unwrap();

        // Recipe: soft-delete, inspect destroyer, restore, force-delete
        let mut post = Userstamps::acting_as(author.id, create!(Post { title: "Spec" }))
            .await
            .unwrap();
        assert!(
            Userstamps::acting_as(moderator.id, post.soft_delete())
                .await
                .unwrap()
        );
        assert_eq!(post.updated_by, Some(author.id));
        assert_eq!(post.deleted_by, Some(moderator.id));

        let trashed = Post::query()
            .only_trashed()
            .with((Post::creator, Post::editor, Post::destroyer))
            .find_or_fail(post.id)
            .await
            .unwrap();
        assert_eq!(trashed.destroyer.as_ref().map(|u| u.id), Some(moderator.id));

        assert!(Userstamps::acting_as(admin.id, post.restore()).await.unwrap());
        assert_eq!(post.deleted_by, None);
        assert_eq!(post.updated_by, Some(admin.id));

        assert!(
            Userstamps::acting_as(admin.id, post.force_delete())
                .await
                .unwrap()
        );
        assert!(Post::find(post.id).await.unwrap().is_none());

        // Recipe: bulk update and bulk soft-delete
        Userstamps::acting_as(author.id, create!(Post { title: "Draft: A" }))
            .await
            .unwrap();
        let updated = Userstamps::acting_as(
            moderator.id,
            Post::query()
                .without_trashed()
                .filter(Post::title.starts_with("Draft:"))
                .update_with_userstamps(values! { title: "Archived" }),
        )
        .await
        .unwrap();
        assert_eq!(updated, 1);

        let deleted = Userstamps::acting_as(
            admin.id,
            Post::query()
                .filter(Post::title.eq("Archived"))
                .delete_with_userstamps(),
        )
        .await
        .unwrap();
        assert_eq!(deleted, 1);

        // Recipe: UUID custom resolver via UserstampsServiceProvider
        let doc = create!(AuditDoc { title: "Policy" }).await.unwrap();
        assert_eq!(doc.created_by, Some(service_actor));
        assert_eq!(doc.updated_by, Some(service_actor));

        // Recipe: pause userstamping during seeding and backfills
        let mut seeded = Userstamps::acting_as(
            author.id,
            Userstamps::without_userstamping(create!(Post { title: "System seed" })),
        )
        .await
        .unwrap();
        assert_eq!(seeded.created_by, None);
        seeded.stop_userstamping();
        Userstamps::acting_as(author.id, seeded.update().title("Backfilled"))
            .await
            .unwrap();
        assert_eq!(seeded.updated_by, None);
        seeded.start_userstamping();
    })
    .await;
}
