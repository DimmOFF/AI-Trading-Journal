//! SQLite connection, schema bootstrap and default rows.
//!
//! The schema is the same one the Python/SQLAlchemy version creates, so both
//! binaries can read the same `journal.db`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Local;
use rusqlite::{Connection, OptionalExtension};

use crate::config::Config;

pub type Conn = Connection;

const SCHEMA: &str = include_str!("schema.sql");

/// Each entry takes the database one version forward; append a new one when
/// `schema.sql` gains a column and never edit an applied entry. Old journals
/// replay the entries they have not seen yet, keyed by `PRAGMA user_version`.
const MIGRATIONS: &[&[(&str, &str, &str)]] = &[
    &[
        ("trades", "risk_sl", "FLOAT"),
        ("trades", "sl_source", "VARCHAR(8)"),
        ("trades", "sl_delay_seconds", "INTEGER"),
        ("accounts", "kind", "VARCHAR(16)"),
        ("accounts", "hidden_at", "DATETIME"),
        ("accounts", "archived_at", "DATETIME"),
        ("accounts", "challenge", "VARCHAR(64)"),
        ("accounts", "initial_balance", "FLOAT"),
        ("accounts", "target_pct", "FLOAT"),
        ("accounts", "max_dd_pct", "FLOAT"),
        ("accounts", "daily_dd_pct", "FLOAT"),
        ("accounts", "dd_mode", "VARCHAR(8)"),
        ("accounts", "consistency_pct", "FLOAT"),
        ("accounts", "min_days", "INTEGER"),
        ("accounts", "phase_started_at", "DATETIME"),
        ("accounts", "profit_split_pct", "FLOAT"),
        ("accounts", "challenge_cost", "FLOAT"),
        ("accounts", "max_positions", "INTEGER"),
    ],
    &[("accounts", "news_minutes", "INTEGER"), ("accounts", "weekend_rule", "BOOLEAN")],
    &[
        ("news_events", "forecast", "VARCHAR(32)"),
        ("news_events", "previous", "VARCHAR(32)"),
        ("news_events", "notified_at", "DATETIME"),
    ],
    &[("news_events", "actual", "VARCHAR(32)"), ("news_events", "details", "TEXT")],
];

const SCHEMA_VERSION: i32 = MIGRATIONS.len() as i32;

/// Journal mode picked once per process by `init` after probing the filesystem.
static JOURNAL_MODE: OnceLock<&'static str> = OnceLock::new();

pub const DEFAULT_TAGS: [(&str, &[&str]); 3] = [
    (
        "setup",
        &[
            "Breakout",
            "Pullback",
            "Reversal",
            "Range",
            "Trend continuation",
            "Support/Resistance",
            "Liquidity sweep",
            "News",
        ],
    ),
    (
        "emotion",
        &[
            "Calm",
            "Confident",
            "FOMO",
            "Fear",
            "Greed",
            "Revenge",
            "Impatient",
            "Bored",
            "Frustrated",
            "Overconfident",
        ],
    ),
    (
        "mistake",
        &[
            "No SL",
            "Moved SL",
            "Early exit",
            "Late entry",
            "Chased entry",
            "Oversized",
            "Overtrading",
            "Ignored plan",
            "Revenge trade",
            "Held loser too long",
            "Traded news",
        ],
    ),
];

pub fn open(cfg: &Config) -> Result<Conn> {
    let conn = Connection::open(cfg.db_path())
        .with_context(|| format!("opening {}", cfg.db_path().display()))?;
    conn.busy_timeout(Duration::from_millis(5000))?;
    // The pragma alone can succeed on a shared folder and the first write then
    // fail, so every switch is proven with a real transaction.
    let mode = JOURNAL_MODE.get().copied().unwrap_or("WAL");
    if conn
        .execute_batch(&format!("PRAGMA journal_mode={mode}; BEGIN IMMEDIATE; COMMIT;"))
        .is_err()
    {
        tracing::warn!("{mode} journal is unavailable on this filesystem, using the rollback journal");
        conn.execute_batch("ROLLBACK;").ok();
        conn.execute_batch("PRAGMA journal_mode=DELETE;").context(
            "the data folder can't run SQLite WAL: move the app to a local folder such as C:\\TJ",
        )?;
    }
    conn.execute_batch("PRAGMA foreign_keys=ON;")?;
    register_functions(&conn)?;
    Ok(conn)
}

/// SQLite has no timezone database, so the weekday/hour filter asks Rust to
/// convert a stored UTC timestamp into the display timezone.
pub(crate) fn register_functions(conn: &Connection) -> rusqlite::Result<()> {
    use rusqlite::functions::FunctionFlags;
    conn.create_scalar_function(
        "tj_local",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let ts: String = ctx.get(0)?;
            let name: String = ctx.get(1)?;
            let (Some(dt), Ok(tz)) = (crate::util::parse_dt(&ts), name.parse::<chrono_tz::Tz>())
            else {
                return Ok(None);
            };
            Ok(Some(dt.with_timezone(&tz).format("%Y-%m-%d %H:%M:%S").to_string()))
        },
    )
}

/// WAL needs shared memory and byte-range locks; shared folders (Windows
/// Sandbox host share, network drives) reject them. Probing on a scratch file
/// keeps the real database out of WAL mode on a filesystem that can't run it.
fn wal_works(probe: &Path) -> bool {
    let ok = Connection::open(probe)
        .and_then(|c| c.execute_batch("PRAGMA journal_mode=WAL; BEGIN IMMEDIATE; COMMIT;"))
        .is_ok();
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", probe.display()));
    }
    ok
}

pub fn init(cfg: &Config) -> Result<()> {
    cfg.ensure_dirs()?;
    let probe = cfg.data_dir.join("tj-wal-probe.db");
    JOURNAL_MODE.get_or_init(|| if wal_works(&probe) { "WAL" } else { "DELETE" });
    let conn = open(cfg)?;
    // An existing journal is copied before its shape changes; a fresh database
    // has nothing to lose.
    if user_version(&conn)? < SCHEMA_VERSION && table_exists(&conn, "trades")? {
        if let Err(err) = backup_before_migration(&conn, cfg) {
            tracing::warn!("pre-migration backup failed: {err:#}");
        }
    }
    conn.execute_batch(SCHEMA)?;
    migrate(&conn)?;
    crate::settings::migrate_legacy_sessions(&conn)?;
    // Overlap is no longer a session: those hours now open with New York.
    conn.execute("UPDATE trades SET session = 'New York' WHERE session = 'Overlap'", [])?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS alembic_version (
            version_num VARCHAR(32) NOT NULL,
            CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num)
        );",
    )?;
    let version: Option<String> = conn
        .query_row("SELECT version_num FROM alembic_version LIMIT 1", [], |r| r.get(0))
        .optional()?;
    if version.is_none() {
        conn.execute("INSERT INTO alembic_version (version_num) VALUES ('0002')", [])?;
    }
    seed_defaults(&conn)?;
    // A failed backup must not stop the app: the journal is still usable.
    if let Err(err) = backup_daily(&conn, cfg) {
        tracing::warn!("database backup failed: {err:#}");
    }
    Ok(())
}

const BACKUPS_KEPT: usize = 7;

/// One `VACUUM INTO` backup per day, pruned to the last seven.
fn backup_daily(conn: &Conn, cfg: &Config) -> Result<()> {
    let dir = cfg.data_dir.join("backups");
    std::fs::create_dir_all(&dir)?;
    let name = format!("journal-{}.db", Local::now().format("%Y-%m-%d"));
    if dir.join(&name).exists() {
        return Ok(());
    }
    backup_into(conn, &dir, &name)?;
    prune_backups(&dir, BACKUPS_KEPT)?;
    Ok(())
}

/// "Save a copy" from Settings: always writes a new file, whatever the date.
pub fn backup_now(cfg: &Config) -> Result<PathBuf> {
    let conn = open(cfg)?;
    let dir = cfg.data_dir.join("backups");
    std::fs::create_dir_all(&dir)?;
    let name = format!("journal-{}.db", Local::now().format("%Y-%m-%d-%H%M%S"));
    let path = backup_into(&conn, &dir, &name)?;
    prune_backups(&dir, BACKUPS_KEPT)?;
    Ok(path)
}

fn backup_into(conn: &Conn, dir: &Path, name: &str) -> Result<PathBuf> {
    let target = dir.join(name);
    // VACUUM INTO refuses an existing file; the temp name keeps a half-written
    // backup from ever looking complete.
    let tmp = dir.join("journal.tmp");
    let _ = std::fs::remove_file(&tmp);
    conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy().as_ref()])
        .with_context(|| format!("writing backup to {}", tmp.display()))?;
    std::fs::rename(&tmp, &target)?;
    Ok(target)
}

fn prune_backups(dir: &Path, keep: usize) -> Result<()> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("journal-") && name.ends_with(".db"))
        })
        .collect();
    files.sort();
    for old in files.iter().rev().skip(keep) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

fn has_column(conn: &Conn, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn user_version(conn: &Conn) -> Result<i32> {
    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

fn table_exists(conn: &Conn, table: &str) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn backup_before_migration(conn: &Conn, cfg: &Config) -> Result<PathBuf> {
    let dir = cfg.data_dir.join("backups");
    std::fs::create_dir_all(&dir)?;
    let name = format!(
        "journal-before-v{SCHEMA_VERSION}-{}.db",
        Local::now().format("%Y-%m-%d-%H%M%S")
    );
    let path = backup_into(conn, &dir, &name)?;
    prune_backups(&dir, BACKUPS_KEPT)?;
    Ok(path)
}

/// Bring an Alembic-0001 database up to the current shape, one version at a
/// time. The column checks stay because Alembic databases never recorded a
/// version and may already have some of the columns.
fn migrate(conn: &Conn) -> Result<()> {
    for (version, steps) in MIGRATIONS.iter().enumerate().skip(user_version(conn)? as usize) {
        for &(table, column, kind) in steps.iter() {
            if !has_column(conn, table, column)? {
                conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
            }
        }
        conn.pragma_update(None, "user_version", (version + 1) as i64)?;
    }
    Ok(())
}

fn seed_defaults(conn: &Conn) -> Result<()> {
    let any: Option<i64> = conn
        .query_row("SELECT id FROM tags LIMIT 1", [], |r| r.get(0))
        .optional()?;
    if any.is_none() {
        for (category, names) in DEFAULT_TAGS {
            for name in names {
                conn.execute(
                    "INSERT INTO tags (category, name) VALUES (?1, ?2)",
                    rusqlite::params![category, name],
                )?;
            }
        }
    }
    Ok(())
}

/// The account dictated trades go to, created on first use.
pub fn manual_account(conn: &Conn) -> Result<i64> {
    if let Some(id) = conn
        .query_row("SELECT id FROM accounts WHERE source = 'manual' LIMIT 1", [], |r| r.get(0))
        .optional()?
    {
        return Ok(id);
    }
    let mt5_currency: Option<String> = conn
        .query_row(
            "SELECT currency FROM accounts WHERE source = 'mt5' ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    conn.execute(
        "INSERT INTO accounts (source, name, currency, utc_offset_sec, created_at)
         VALUES ('manual', 'Manual journal', ?1, 0, ?2)",
        rusqlite::params![mt5_currency.unwrap_or_else(|| "USD".into()), crate::util::db_dt(&crate::util::now())],
    )?;
    Ok(conn.last_insert_rowid())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_cfg(tag: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("tj-db-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Config {
            data_dir: dir,
            mt5_dir: None,
            web_dist: PathBuf::new(),
            host: "127.0.0.1".into(),
            port: 0,
            sync_throttle_seconds: 30.0,
        }
    }

    fn journal_mode(conn: &Conn) -> String {
        conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn journal_mode_is_wal_on_a_local_file() {
        let cfg = temp_cfg("wal");
        let conn = open(&cfg).unwrap();
        assert_eq!(journal_mode(&conn), "wal");
        drop(conn);
        std::fs::remove_dir_all(&cfg.data_dir).ok();
    }

    #[test]
    fn wal_probe_rejects_a_folder_that_cannot_write_wal() {
        let cfg = temp_cfg("probe");
        let probe = cfg.data_dir.join("tj-wal-probe.db");
        assert!(wal_works(&probe));
        // A directory where the -wal file belongs makes WAL fail, like a shared folder.
        std::fs::create_dir_all(format!("{}-wal", probe.display())).unwrap();
        assert!(!wal_works(&probe));
        std::fs::remove_dir_all(&cfg.data_dir).ok();
    }

    #[test]
    fn falls_back_to_rollback_journal_when_wal_fails() {
        let cfg = temp_cfg("fallback");
        {
            let conn = Connection::open(cfg.db_path()).unwrap();
            conn.execute_batch("PRAGMA journal_mode=DELETE;").unwrap();
        }
        // A directory where SQLite wants its -wal file makes WAL fail like a shared folder does.
        std::fs::create_dir_all(cfg.db_path().with_extension("db-wal")).unwrap();

        let conn = open(&cfg).unwrap();
        assert_eq!(journal_mode(&conn), "delete");
        drop(conn);
        std::fs::remove_dir_all(&cfg.data_dir).ok();
    }

    #[test]
    fn backup_on_startup_writes_a_readable_copy_and_prunes() {
        let cfg = temp_cfg("backup");
        init(&cfg).unwrap();
        let dir = cfg.data_dir.join("backups");
        let files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert_eq!(files.len(), 1, "one backup per day");

        let conn = Connection::open(&files[0]).unwrap();
        let tags: i64 = conn
            .query_row("SELECT COUNT(*) FROM tags", [], |row| row.get(0))
            .unwrap();
        assert!(tags > 0, "the backup is a complete database");

        for name in ["journal-2000-01-01.db", "journal-2000-01-02.db"] {
            backup_into(&conn, &dir, name).unwrap();
        }
        prune_backups(&dir, 2).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("journal-"))
            .collect();
        left.sort();
        assert_eq!(left.len(), 2);
        assert!(!left.contains(&"journal-2000-01-01.db".to_string()));

        std::fs::remove_dir_all(&cfg.data_dir).ok();
    }

    fn pre_migration_backups(cfg: &Config) -> usize {
        std::fs::read_dir(cfg.data_dir.join("backups"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("journal-before-v"))
            .count()
    }

    #[test]
    fn a_fresh_database_records_the_schema_version_without_a_backup() {
        let cfg = temp_cfg("fresh-version");
        init(&cfg).unwrap();
        let conn = open(&cfg).unwrap();
        assert_eq!(user_version(&conn).unwrap(), SCHEMA_VERSION);
        drop(conn);
        assert_eq!(pre_migration_backups(&cfg), 0);
        std::fs::remove_dir_all(&cfg.data_dir).ok();
    }

    #[test]
    fn an_old_database_is_backed_up_once_and_migrated() {
        let cfg = temp_cfg("migrate");
        std::fs::create_dir_all(&cfg.data_dir).unwrap();
        {
            let conn = Connection::open(cfg.db_path()).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            // A journal from before the column existed, with no recorded version.
            conn.execute_batch("ALTER TABLE accounts DROP COLUMN max_positions;").unwrap();
        }

        init(&cfg).unwrap();
        let conn = open(&cfg).unwrap();
        assert_eq!(user_version(&conn).unwrap(), SCHEMA_VERSION);
        assert!(has_column(&conn, "accounts", "max_positions").unwrap());
        drop(conn);
        assert_eq!(pre_migration_backups(&cfg), 1);

        // Already current: no second copy of the same journal.
        init(&cfg).unwrap();
        assert_eq!(pre_migration_backups(&cfg), 1);
        std::fs::remove_dir_all(&cfg.data_dir).ok();
    }
}
