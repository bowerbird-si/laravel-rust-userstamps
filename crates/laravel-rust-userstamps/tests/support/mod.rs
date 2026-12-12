//! Shared multi-database test harness for SQLite, PostgreSQL, and MySQL.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use laravel::Application;
use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::foundation::ApplicationBuilder;

pub const TEST_TABLES: [&str; 6] = [
    "delete_audit",
    "default_foos",
    "uuid_foos",
    "foos",
    "users",
    "migration_target",
];

#[derive(Clone, Copy, Debug)]
pub enum Backend {
    Sqlite,
    #[cfg(feature = "postgres")]
    Postgres,
    #[cfg(feature = "mysql")]
    Mysql,
}

impl Backend {
    fn url_variable(self) -> Option<&'static str> {
        match self {
            Self::Sqlite => None,
            #[cfg(feature = "postgres")]
            Self::Postgres => Some("TEST_POSTGRES_URL"),
            #[cfg(feature = "mysql")]
            Self::Mysql => Some("TEST_MYSQL_URL"),
        }
    }

    pub async fn run<F>(
        self,
        builder: ApplicationBuilder,
        test: impl FnOnce(Application) -> F + Send + 'static,
    ) where
        F: Future<Output = ()> + Send + 'static,
    {
        let directory = tempfile::tempdir().unwrap();
        let (url, _lock) = if let Some(var) = self.url_variable() {
            let Ok(url) = std::env::var(var) else {
                eprintln!("Skipping {self:?} test: {var} is unset.");
                return;
            };
            static SERVER_DB_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
            (url, Some(SERVER_DB_LOCK.lock().await))
        } else {
            (
                format!(
                    "sqlite://{}?mode=rwc",
                    directory.path().join("test.sqlite").display()
                ),
                None,
            )
        };

        let mut connection = ConnectionConfig::new(url);
        connection.max_connections = 4;
        let app = builder
            .with_config(move |config, _| {
                config.database.default = "integration".to_owned();
                config
                    .database
                    .connections
                    .insert("integration".to_owned(), connection);
            })
            .create();

        drop_test_tables(&app).await;

        let result = tokio::spawn({
            let app = app.clone();
            async move {
                test(app).await;
            }
        })
        .await;

        drop_test_tables(&app).await;

        if let Err(err) = result {
            std::panic::resume_unwind(err.into_panic());
        }
    }
}

async fn drop_test_tables(app: &Application) {
    app.scope(async || {
        let conn = db::default_connection().unwrap();
        for table in TEST_TABLES {
            conn.schema().drop_if_exists(table).await.unwrap();
        }
    })
    .await;
}
