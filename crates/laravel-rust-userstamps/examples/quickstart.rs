//! Quick start: the README shows this program, and CI builds and runs it.

use laravel::Application;
use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::model::{BelongsTo, create, model};
use laravel::time::Timestamp;
use laravel_rust_userstamps::{
    Userstamps, UserstampsBlueprintExt as _, UserstampsModelExt as _, impl_userstamps,
};

#[model]
struct User {
    id: i64,
    name: String,
}

#[model(hooks)]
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

#[tokio::main]
async fn main() -> laravel::Result<()> {
    let dir = tempfile::tempdir()?;
    let db_url = format!("sqlite://{}?mode=rwc", dir.path().join("app.sqlite").display());

    let app = Application::configure()
        .with_config(move |config, _| {
            config.database.default = "sqlite".to_owned();
            config
                .database
                .connections
                .insert("sqlite".to_owned(), ConnectionConfig::new(db_url));
        })
        .create();

    app.scope(async || -> laravel::Result<()> {
        let conn = db::default_connection()?;
        conn.schema()
            .create("users", |table| {
                table.id();
                table.string("name");
            })
            .await?;
        conn.schema()
            .create("posts", |table| {
                table.id();
                table.string("title");
                table.soft_deletes();
                table.userstamps();
                table.userstamp_soft_deletes();
            })
            .await?;

        let author = create!(User { name: "User One" }).await?;
        let editor = create!(User { name: "User Two" }).await?;

        let mut post = Userstamps::acting_as(author.id, create!(Post { title: "Draft" })).await?;
        assert_eq!(post.created_by, Some(author.id));
        assert_eq!(post.updated_by, Some(author.id));

        Userstamps::acting_as(editor.id, post.update().title("Published")).await?;
        assert_eq!(post.created_by, Some(author.id));
        assert_eq!(post.updated_by, Some(editor.id));

        assert!(Userstamps::acting_as(editor.id, post.soft_delete()).await?);
        assert_eq!(post.deleted_by, Some(editor.id));
        assert_eq!(post.updated_by, Some(editor.id));

        assert!(Userstamps::acting_as(author.id, post.restore()).await?);
        assert_eq!(post.deleted_by, None);
        assert_eq!(post.updated_by, Some(author.id));

        let loaded = Post::query()
            .with((Post::creator, Post::editor))
            .find_or_fail(post.id)
            .await?;
        println!(
            "post={} creator={} editor={}",
            loaded.title,
            loaded.creator.as_ref().map_or("none", |u| u.name.as_str()),
            loaded.editor.as_ref().map_or("none", |u| u.name.as_str()),
        );
        Ok(())
    })
    .await
}
