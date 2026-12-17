//! Language preferences shared by the native windows on the shell's UI thread.

use std::cell::Cell;

use pinlet_core::i18n::{AppLanguage, I18nStrings, ResolvedLanguage};
use windows::Win32::{
    Globalization::GetUserDefaultLocaleName, System::SystemServices::LOCALE_NAME_MAX_LENGTH,
};

thread_local! {
    static SYSTEM: Cell<ResolvedLanguage> = const { Cell::new(ResolvedLanguage::EnUs) };
    static PREFERENCE: Cell<AppLanguage> = const { Cell::new(AppLanguage::EnUs) };
}

pub fn initialize(preference: AppLanguage) -> ResolvedLanguage {
    let mut locale = [0; LOCALE_NAME_MAX_LENGTH as usize];
    // SAFETY: The Win32 binding passes this writable buffer and its exact length.
    let len = unsafe { GetUserDefaultLocaleName(&mut locale) };
    let tag = (len > 1).then(|| String::from_utf16_lossy(&locale[..len as usize - 1]));
    let system = AppLanguage::System.resolve(tag.as_deref());
    SYSTEM.set(system);
    PREFERENCE.set(preference);
    system
}

pub fn set_preference(preference: AppLanguage) -> bool {
    PREFERENCE.replace(preference) != preference
}

pub fn preference() -> AppLanguage {
    PREFERENCE.get()
}

pub fn resolved() -> ResolvedLanguage {
    preference().explicit().unwrap_or_else(|| SYSTEM.get())
}

pub fn strings() -> &'static I18nStrings {
    resolved().strings()
}
