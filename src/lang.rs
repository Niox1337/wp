//! The language of the interface: English or Simplified Chinese.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Makes the rest of the run speak English.
pub fn english() {
    ENGLISH.store(true, Ordering::Relaxed);
}

/// Whether the interface is in Chinese: the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is
/// set names Chinese, or the system does when none is set.
pub fn chinese() -> bool {
    static CHINESE: OnceLock<bool> = OnceLock::new();
    !ENGLISH.load(Ordering::Relaxed)
        && *CHINESE.get_or_init(|| {
            ["LC_ALL", "LC_MESSAGES", "LANG"]
                .iter()
                .filter_map(|name| std::env::var(name).ok())
                .find(|value| !value.is_empty())
                .or_else(sys_locale::get_locale)
                .is_some_and(|locale| locale.to_lowercase().starts_with("zh"))
        })
}

/// The first text, or the second when the interface is in Chinese.
macro_rules! t {
    ($english:expr, $chinese:expr $(,)?) => {
        if $crate::lang::chinese() {
            $chinese
        } else {
            $english
        }
    };
}

/// Like `format!` with the English and the Chinese format string. Arguments after the two
/// strings go to both.
macro_rules! tf {
    ($english:literal, $chinese:literal $(, $($arg:tt)*)?) => {
        if $crate::lang::chinese() {
            format!($chinese $(, $($arg)*)?)
        } else {
            format!($english $(, $($arg)*)?)
        }
    };
}

pub(crate) use {t, tf};
