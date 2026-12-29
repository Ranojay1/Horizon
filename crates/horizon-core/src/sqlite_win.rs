#[cfg(windows)]
mod win_impl {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::path::Path;
    use std::sync::OnceLock;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, PCWSTR};

    pub const SQLITE_OK: c_int = 0;
    pub const SQLITE_ROW: c_int = 100;
    pub const SQLITE_OPEN_READONLY: c_int = 0x0000_0001;
    pub const SQLITE_OPEN_NOMUTEX: c_int = 0x0000_8000;

    type FnOpenV2 = unsafe extern "C" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
    type FnCloseV2 = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnBusyTimeout = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
    type FnPrepareV2 = unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        c_int,
        *mut *mut c_void,
        *mut *const c_char,
    ) -> c_int;
    type FnStep = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnFinalize = unsafe extern "C" fn(*mut c_void) -> c_int;
    type FnBindInt64 = unsafe extern "C" fn(*mut c_void, c_int, i64) -> c_int;
    type FnColumnInt64 = unsafe extern "C" fn(*mut c_void, c_int) -> i64;
    type FnColumnText = unsafe extern "C" fn(*mut c_void, c_int) -> *const u8;
    type FnColumnBlob = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_void;
    type FnColumnBytes = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

    struct SqliteApi {
        open_v2: FnOpenV2,
        close_v2: FnCloseV2,
        busy_timeout: FnBusyTimeout,
        prepare_v2: FnPrepareV2,
        step: FnStep,
        finalize: FnFinalize,
        bind_int64: FnBindInt64,
        column_int64: FnColumnInt64,
        column_text: FnColumnText,
        column_blob: FnColumnBlob,
        column_bytes: FnColumnBytes,
    }

    unsafe impl Send for SqliteApi {}
    unsafe impl Sync for SqliteApi {}

    static API: OnceLock<Option<SqliteApi>> = OnceLock::new();

    fn load_api() -> Option<&'static SqliteApi> {
        API.get_or_init(|| unsafe {
            let dll: Vec<u16> = "winsqlite3.dll"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let hmod = LoadLibraryW(PCWSTR(dll.as_ptr())).ok()?;

            macro_rules! sym {
                ($name:expr, $ty:ty) => {{
                    let cname = concat!($name, "\0");
                    let proc: unsafe extern "system" fn() -> isize =
                        GetProcAddress(hmod, PCSTR(cname.as_ptr()))?;
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(proc)
                }};
            }

            Some(SqliteApi {
                open_v2: sym!("sqlite3_open_v2", FnOpenV2),
                close_v2: sym!("sqlite3_close_v2", FnCloseV2),
                busy_timeout: sym!("sqlite3_busy_timeout", FnBusyTimeout),
                prepare_v2: sym!("sqlite3_prepare_v2", FnPrepareV2),
                step: sym!("sqlite3_step", FnStep),
                finalize: sym!("sqlite3_finalize", FnFinalize),
                bind_int64: sym!("sqlite3_bind_int64", FnBindInt64),
                column_int64: sym!("sqlite3_column_int64", FnColumnInt64),
                column_text: sym!("sqlite3_column_text", FnColumnText),
                column_blob: sym!("sqlite3_column_blob", FnColumnBlob),
                column_bytes: sym!("sqlite3_column_bytes", FnColumnBytes),
            })
        })
        .as_ref()
    }

    pub struct SqliteDb {
        api: &'static SqliteApi,
        raw: *mut c_void,
    }

    impl SqliteDb {
        pub fn open_readonly(path: &Path) -> Option<Self> {
            let api = load_api()?;
            let path_str = path.to_str()?;
            let cpath = CString::new(path_str).ok()?;
            let mut db: *mut c_void = std::ptr::null_mut();
            let rc = unsafe {
                (api.open_v2)(
                    cpath.as_ptr(),
                    &mut db,
                    SQLITE_OPEN_READONLY | SQLITE_OPEN_NOMUTEX,
                    std::ptr::null(),
                )
            };
            if rc != SQLITE_OK || db.is_null() {
                if !db.is_null() {
                    unsafe {
                        let _ = (api.close_v2)(db);
                    }
                }
                return None;
            }
            unsafe {
                let _ = (api.busy_timeout)(db, 200);
            }
            Some(Self { api, raw: db })
        }

        pub fn prepare(&self, sql: &str) -> Option<SqliteStmt<'_>> {
            let csql = CString::new(sql).ok()?;
            let mut stmt: *mut c_void = std::ptr::null_mut();
            let rc = unsafe {
                (self.api.prepare_v2)(
                    self.raw,
                    csql.as_ptr(),
                    -1,
                    &mut stmt,
                    std::ptr::null_mut(),
                )
            };
            if rc != SQLITE_OK || stmt.is_null() {
                return None;
            }
            Some(SqliteStmt {
                api: self.api,
                raw: stmt,
                _db: self,
            })
        }
    }

    impl Drop for SqliteDb {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                unsafe {
                    let _ = (self.api.close_v2)(self.raw);
                }
            }
        }
    }

    pub struct SqliteStmt<'a> {
        api: &'static SqliteApi,
        raw: *mut c_void,
        _db: &'a SqliteDb,
    }

    impl<'a> SqliteStmt<'a> {
        pub fn bind_i64(&self, index: i32, val: i64) -> bool {
            unsafe { (self.api.bind_int64)(self.raw, index, val) == SQLITE_OK }
        }

        pub fn step(&self) -> bool {
            unsafe { (self.api.step)(self.raw) == SQLITE_ROW }
        }

        pub fn col_i64(&self, col: i32) -> i64 {
            unsafe { (self.api.column_int64)(self.raw, col) }
        }

        pub fn col_text(&self, col: i32) -> Option<String> {
            unsafe {
                let ptr = (self.api.column_text)(self.raw, col);
                if ptr.is_null() {
                    return None;
                }
                let len = (self.api.column_bytes)(self.raw, col);
                if len <= 0 {
                    return Some(String::new());
                }
                let slice = std::slice::from_raw_parts(ptr, len as usize);
                Some(String::from_utf8_lossy(slice).to_string())
            }
        }

        pub fn col_blob(&self, col: i32) -> Vec<u8> {
            unsafe {
                let ptr = (self.api.column_blob)(self.raw, col) as *const u8;
                let len = (self.api.column_bytes)(self.raw, col);
                if ptr.is_null() || len <= 0 {
                    return Vec::new();
                }
                std::slice::from_raw_parts(ptr, len as usize).to_vec()
            }
        }
    }

    impl<'a> Drop for SqliteStmt<'a> {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                unsafe {
                    let _ = (self.api.finalize)(self.raw);
                }
            }
        }
    }
}

#[cfg(windows)]
pub use win_impl::{SqliteDb, SqliteStmt};

#[cfg(not(windows))]
mod stub_impl {
    use std::path::Path;

    pub struct SqliteDb;

    impl SqliteDb {
        pub fn open_readonly(_path: &Path) -> Option<Self> {
            None
        }

        pub fn prepare(&self, _sql: &str) -> Option<SqliteStmt<'_>> {
            None
        }
    }

    pub struct SqliteStmt<'a>(std::marker::PhantomData<&'a ()>);

    impl<'a> SqliteStmt<'a> {
        pub fn bind_i64(&self, _index: i32, _val: i64) -> bool {
            false
        }

        pub fn step(&self) -> bool {
            false
        }

        pub fn col_i64(&self, _col: i32) -> i64 {
            0
        }

        pub fn col_text(&self, _col: i32) -> Option<String> {
            None
        }

        pub fn col_blob(&self, _col: i32) -> Vec<u8> {
            Vec::new()
        }
    }
}

#[cfg(not(windows))]
pub use stub_impl::{SqliteDb, SqliteStmt};
