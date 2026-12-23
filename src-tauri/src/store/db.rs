use crate::error::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::path::Path;

pub struct Db {
    pool: SqlitePool,
}

impl Db {
    pub async fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            // SQLite disables foreign keys per connection by default, so the
            // schema's REFERENCES clauses would otherwise be decorative.
            .foreign_keys(true)
            // WAL lets the UI read while a long extraction writes.
            .journal_mode(SqliteJournalMode::Wal);

        let pool = SqlitePoolOptions::new().max_connections(5).connect_with(options).await?;

        sqlx::migrate!("./migrations").run(&pool).await?;

        Ok(Self { pool })
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

/// RFC 3339 in UTC. Stored as TEXT so the format is explicit and sorts
/// lexicographically, which `ORDER BY created_at` relies on.
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
pub mod tests {
    use super::Db;
    use crate::store::models::{NewProfileSource, NewTemplateQuestion};
    use crate::store::{profile, questions, settings};

    /// Each test gets its own file: `:memory:` would give every pool
    /// connection a separate empty database, so migrations would appear to
    /// vanish between queries.
    pub async fn db(name: &str) -> (Db, tempdir::Guard) {
        let guard = tempdir::Guard::new(name);
        let db = Db::open(&guard.path().join("app.db")).await.expect("open");
        (db, guard)
    }

    /// sqlx hashes each migration's raw bytes and stores that hash in the
    /// database it creates, so a CRLF checkout and an LF checkout of the same
    /// commit disagree about every checksum. v0.1.0 shipped that way: GitHub's
    /// windows runners default to core.autocrlf=true, and the released app
    /// refused to open the database its own dev build had made -- closing
    /// instantly, with no message, because setup fails before there is a
    /// window to show one in. `.gitattributes` pins the endings; this fails on
    /// whatever platform builds it if that protection is ever lost.
    #[test]
    fn migrations_have_no_carriage_returns() {
        for m in sqlx::migrate!("./migrations").iter() {
            assert!(
                !m.sql.contains('\r'),
                "migration {} ({}) was checked out with CRLF endings",
                m.version,
                m.description
            );
        }
    }

    pub mod tempdir {
        use std::path::{Path, PathBuf};

        pub struct Guard(PathBuf);

        impl Guard {
            pub fn new(name: &str) -> Self {
                let dir = std::env::temp_dir().join(format!(
                    "wjb-test-{name}-{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                ));
                std::fs::create_dir_all(&dir).unwrap();
                Self(dir)
            }
            pub fn path(&self) -> &Path {
                &self.0
            }
        }

        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[tokio::test]
    async fn migrations_apply_and_settings_round_trip() {
        let (db, _g) = db("settings").await;
        assert_eq!(settings::get(db.pool(), "model").await.unwrap(), None);

        settings::set(db.pool(), "model", "claude-opus-5-5").await.unwrap();
        settings::set(db.pool(), "model", "claude-sonnet-5-5").await.unwrap();

        // Second set must update, not fail on the primary key.
        assert_eq!(
            settings::get(db.pool(), "model").await.unwrap().as_deref(),
            Some("claude-sonnet-5-5")
        );
    }

    #[tokio::test]
    async fn creating_a_profile_deactivates_the_previous_one() {
        let (db, _g) = db("profile-active").await;

        let first = profile::create(db.pool(), "Dev").await.unwrap();
        assert_eq!(profile::active(db.pool()).await.unwrap().unwrap().id, first.id);

        // The partial unique index on is_active would reject this if the
        // transaction did not clear the old active row first.
        let second = profile::create(db.pool(), "Designer").await.unwrap();
        assert_eq!(profile::active(db.pool()).await.unwrap().unwrap().id, second.id);
        assert_eq!(profile::list(db.pool()).await.unwrap().len(), 2);

        profile::set_active(db.pool(), first.id).await.unwrap();
        assert_eq!(profile::active(db.pool()).await.unwrap().unwrap().id, first.id);
    }

    #[tokio::test]
    async fn deleting_a_profile_cascades_to_its_sources() {
        let (db, _g) = db("cascade").await;
        let p = profile::create(db.pool(), "Dev").await.unwrap();

        profile::add_source(
            db.pool(),
            p.id,
            &NewProfileSource {
                kind: "text".into(),
                label: "Pasted bio".into(),
                location: None,
                extracted_text: Some("I build things.".into()),
            },
        )
        .await
        .unwrap();

        assert_eq!(profile::sources(db.pool(), p.id).await.unwrap().len(), 1);

        profile::delete(db.pool(), p.id).await.unwrap();
        // Proves PRAGMA foreign_keys is actually on for pooled connections.
        assert!(profile::sources(db.pool(), p.id).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn pasted_text_is_stamped_but_a_url_is_not() {
        let (db, _g) = db("stamp").await;
        let p = profile::create(db.pool(), "Dev").await.unwrap();

        let text = profile::add_source(
            db.pool(),
            p.id,
            &NewProfileSource {
                kind: "text".into(),
                label: "Bio".into(),
                location: None,
                extracted_text: Some("hi".into()),
            },
        )
        .await
        .unwrap();
        assert!(text.extracted_at.is_some());

        let url = profile::add_source(
            db.pool(),
            p.id,
            &NewProfileSource {
                kind: "url".into(),
                label: "Portfolio".into(),
                location: Some("https://example.com".into()),
                extracted_text: None,
            },
        )
        .await
        .unwrap();
        assert!(url.extracted_at.is_none(), "nothing fetched yet");
    }

    #[tokio::test]
    async fn questions_dedupe_by_normalised_text_per_scope() {
        let (db, _g) = db("questions").await;

        let q = |text: &str, answer: &str, scope: Option<&str>| NewTemplateQuestion {
            question_text: text.into(),
            answer: answer.into(),
            field_type: "text".into(),
            site_scope: scope.map(str::to_string),
        };

        questions::upsert(db.pool(), &q("Expected rate?", "$25/hr", None)).await.unwrap();
        // Different wording, same normalised key: must overwrite.
        questions::upsert(db.pool(), &q("  expected   RATE  ", "$30/hr", None)).await.unwrap();

        let all = questions::list(db.pool()).await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].answer, "$30/hr");

        // A site-scoped answer is a separate row, which is what the
        // COALESCE(site_scope,'') index exists to allow.
        questions::upsert(db.pool(), &q("Expected rate?", "$40/hr", Some("upwork"))).await.unwrap();
        assert_eq!(questions::list(db.pool()).await.unwrap().len(), 2);
    }
}
