//! The person logged in at the screen.
//!
//! The app relaunches itself as root, so `$HOME` and `app_data_dir()` point at
//! `/var/root`. Anything the game or the login session has to read must go in
//! this user's home instead.

use std::ffi::CStr;
use std::path::PathBuf;

pub struct ConsoleUser {
    pub uid: libc::uid_t,
    pub gid: libc::gid_t,
    pub home: PathBuf,
}

impl ConsoleUser {
    pub fn current() -> Option<Self> {
        unsafe {
            let mut stat: libc::stat = std::mem::zeroed();
            if libc::stat(c"/dev/console".as_ptr(), &mut stat) != 0 {
                return None;
            }
            let passwd = libc::getpwuid(stat.st_uid);
            if passwd.is_null() {
                return None;
            }
            let home = CStr::from_ptr((*passwd).pw_dir).to_str().ok()?;
            if home.is_empty() {
                return None;
            }
            Some(Self {
                uid: stat.st_uid,
                gid: (*passwd).pw_gid,
                home: PathBuf::from(home),
            })
        }
    }
}
