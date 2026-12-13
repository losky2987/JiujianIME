//! SQLite storage for JiujianIME settings.

use std::error::Error as StdError;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::fmt;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::{fs, io, ptr, slice, str};

use crate::windows_call;

pub const CONFIG_DB_FILENAME: &str = "jiujianime.t9.chinese.config.db";

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
// SQLite's SQLITE_TRANSIENT sentinel tells SQLite to copy the binding before returning.
const SQLITE_TRANSIENT: *const c_void = usize::MAX as *const c_void;

#[repr(C)]
struct Sqlite {
    _opaque: [u8; 0],
}

#[repr(C)]
struct SqliteStatement {
    _opaque: [u8; 0],
}

#[link(name = "winsqlite3")]
unsafe extern "C" {
    fn sqlite3_open16(filename: *const u16, db: *mut *mut Sqlite) -> c_int;
    fn sqlite3_close(db: *mut Sqlite) -> c_int;
    fn sqlite3_busy_timeout(db: *mut Sqlite, milliseconds: c_int) -> c_int;
    fn sqlite3_errcode(db: *mut Sqlite) -> c_int;
    fn sqlite3_errmsg(db: *mut Sqlite) -> *const c_char;
    fn sqlite3_prepare_v2(
        db: *mut Sqlite,
        sql: *const c_char,
        bytes: c_int,
        statement: *mut *mut SqliteStatement,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_bind_text(
        statement: *mut SqliteStatement,
        parameter: c_int,
        value: *const c_char,
        bytes: c_int,
        destructor: *const c_void,
    ) -> c_int;
    fn sqlite3_step(statement: *mut SqliteStatement) -> c_int;
    fn sqlite3_column_text(statement: *mut SqliteStatement, column: c_int) -> *const u8;
    fn sqlite3_column_bytes(statement: *mut SqliteStatement, column: c_int) -> c_int;
    fn sqlite3_changes(db: *mut Sqlite) -> c_int;
    fn sqlite3_finalize(statement: *mut SqliteStatement) -> c_int;
}

#[derive(Debug)]
pub enum ConfigDbError {
    Io(io::Error),
    Sqlite { code: i32, message: String },
    TextTooLong,
    InvalidUtf8(str::Utf8Error),
}

impl fmt::Display for ConfigDbError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::Sqlite { code, message } => write!(formatter, "SQLite error {code}: {message}"),
            Self::TextTooLong => formatter.write_str("setting exceeds SQLite's text length limit"),
            Self::InvalidUtf8(error) => write!(formatter, "invalid UTF-8 setting: {error}"),
        }
    }
}

impl StdError for ConfigDbError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::InvalidUtf8(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for ConfigDbError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// A SQLite connection to the per-user settings database.
pub struct ConfigDb {
    handle: ptr::NonNull<Sqlite>,
}

impl ConfigDb {
    pub fn default_path() -> Result<PathBuf, ConfigDbError> {
        Ok(windows_call::local_app_data()?
            .join("JiujianIME")
            .join(CONFIG_DB_FILENAME))
    }

    pub fn open_default() -> Result<Self, ConfigDbError> {
        Self::open(&Self::default_path()?)
    }

    /// Opens the settings database in the supplied directory, creating it if needed.
    pub fn open_in(directory: impl AsRef<Path>) -> Result<Self, ConfigDbError> {
        Self::open(&directory.as_ref().join(CONFIG_DB_FILENAME))
    }

    fn open(path: &Path) -> Result<Self, ConfigDbError> {
        let path = std::path::absolute(path)?;
        let mut wide_path: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide_path.contains(&0) {
            return Err(
                io::Error::new(io::ErrorKind::InvalidInput, "database path contains NUL").into(),
            );
        }
        wide_path.push(0);
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }

        let mut handle = ptr::null_mut();
        let result = unsafe { sqlite3_open16(wide_path.as_ptr(), &mut handle) };
        let handle = ptr::NonNull::new(handle).ok_or_else(|| ConfigDbError::Sqlite {
            code: result,
            message: "no database handle returned".to_owned(),
        })?;
        // SQLite can return a handle on failure. Drop closes it on either path.
        let database = Self { handle };
        database.check(result)?;
        database.check(unsafe { sqlite3_busy_timeout(handle.as_ptr(), 5_000) })?;
        database
            .prepare(
                c"CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL
            ) WITHOUT ROWID",
            )?
            .finish()?;
        Ok(database)
    }

    /// Reads a setting. A missing setting returns `Ok(None)`.
    pub fn get(&self, key: &str) -> Result<Option<String>, ConfigDbError> {
        let statement = self.prepare(c"SELECT value FROM settings WHERE key = ?1")?;
        statement.bind(1, key)?;
        match unsafe { sqlite3_step(statement.handle.as_ptr()) } {
            SQLITE_DONE => Ok(None),
            SQLITE_ROW => {
                let text = unsafe { sqlite3_column_text(statement.handle.as_ptr(), 0) };
                if text.is_null() {
                    return Err(self.error(unsafe { sqlite3_errcode(self.handle.as_ptr()) }));
                }
                let size = unsafe { sqlite3_column_bytes(statement.handle.as_ptr(), 0) };
                let bytes = unsafe { slice::from_raw_parts(text, size as usize) };
                let value = str::from_utf8(bytes).map_err(ConfigDbError::InvalidUtf8)?;
                Ok(Some(value.to_owned()))
            }
            code => Err(self.error(code)),
        }
    }

    /// Inserts or replaces one setting in a single SQLite statement.
    pub fn set(&self, key: &str, value: &str) -> Result<(), ConfigDbError> {
        let statement = self.prepare(
            c"INSERT INTO settings (key, value) VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )?;
        statement.bind(1, key)?;
        statement.bind(2, value)?;
        statement.finish()
    }

    /// Atomically writes a setting when its previous value matches, including absence.
    pub fn compare_exchange(
        &self,
        key: &str,
        expected: Option<&str>,
        value: &str,
    ) -> Result<bool, ConfigDbError> {
        let statement = if let Some(expected) = expected {
            let statement =
                self.prepare(c"UPDATE settings SET value = ?2 WHERE key = ?1 AND value = ?3")?;
            statement.bind(3, expected)?;
            statement
        } else {
            self.prepare(
                c"INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO NOTHING",
            )?
        };
        statement.bind(1, key)?;
        statement.bind(2, value)?;
        statement.finish()?;
        Ok(unsafe { sqlite3_changes(self.handle.as_ptr()) } != 0)
    }

    /// Deletes a setting and reports whether it existed.
    pub fn remove(&self, key: &str) -> Result<bool, ConfigDbError> {
        let statement = self.prepare(c"DELETE FROM settings WHERE key = ?1")?;
        statement.bind(1, key)?;
        statement.finish()?;
        Ok(unsafe { sqlite3_changes(self.handle.as_ptr()) } != 0)
    }

    fn prepare(&self, sql: &CStr) -> Result<Statement<'_>, ConfigDbError> {
        let mut handle = ptr::null_mut();
        let result = unsafe {
            sqlite3_prepare_v2(
                self.handle.as_ptr(),
                sql.as_ptr(),
                -1,
                &mut handle,
                ptr::null_mut(),
            )
        };
        self.check(result)?;
        Ok(Statement {
            database: self,
            handle: ptr::NonNull::new(handle).expect("fixed SQL must contain a statement"),
        })
    }

    fn check(&self, code: c_int) -> Result<(), ConfigDbError> {
        if code == SQLITE_OK {
            Ok(())
        } else {
            Err(self.error(code))
        }
    }

    fn error(&self, code: c_int) -> ConfigDbError {
        let message = unsafe { CStr::from_ptr(sqlite3_errmsg(self.handle.as_ptr())) };
        ConfigDbError::Sqlite {
            code,
            message: message.to_string_lossy().into_owned(),
        }
    }
}

impl Drop for ConfigDb {
    fn drop(&mut self) {
        unsafe { sqlite3_close(self.handle.as_ptr()) };
    }
}

struct Statement<'db> {
    database: &'db ConfigDb,
    handle: ptr::NonNull<SqliteStatement>,
}

impl Statement<'_> {
    fn bind(&self, parameter: i32, value: &str) -> Result<(), ConfigDbError> {
        let length = i32::try_from(value.len()).map_err(|_| ConfigDbError::TextTooLong)?;
        self.database.check(unsafe {
            sqlite3_bind_text(
                self.handle.as_ptr(),
                parameter,
                value.as_ptr().cast(),
                length,
                SQLITE_TRANSIENT,
            )
        })
    }

    fn finish(self) -> Result<(), ConfigDbError> {
        match unsafe { sqlite3_step(self.handle.as_ptr()) } {
            SQLITE_DONE => Ok(()),
            code => Err(self.database.error(code)),
        }
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        unsafe { sqlite3_finalize(self.handle.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_and_removes_utf8_settings() -> Result<(), Box<dyn StdError>> {
        let default_path = ConfigDb::default_path()?;
        assert!(default_path.is_absolute());
        assert!(default_path.ends_with(Path::new("JiujianIME").join(CONFIG_DB_FILENAME)));

        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "JiujianIME-配置-{}-{timestamp}",
            std::process::id()
        ));
        let key = "拼音'\0布局";

        {
            let database = ConfigDb::open_in(&directory)?;
            assert_eq!(database.get(key)?, None);
            database.set(key, "")?;
            assert_eq!(database.get(key)?.as_deref(), Some(""));
            assert!(!database.compare_exchange(key, None, "bad")?);
            assert!(database.compare_exchange(key, Some(""), "new")?);
            assert!(!database.compare_exchange(key, Some(""), "bad")?);
            assert!(database.compare_exchange("absent", None, "present")?);
            database.set(key, "微软拼音\0九键")?;
        }

        {
            let database = ConfigDb::open_in(&directory)?;
            assert_eq!(database.get(key)?.as_deref(), Some("微软拼音\0九键"));
            assert!(database.remove(key)?);
            assert!(!database.remove(key)?);
        }

        fs::remove_file(directory.join(CONFIG_DB_FILENAME))?;
        fs::remove_dir(directory)?;
        Ok(())
    }
}
