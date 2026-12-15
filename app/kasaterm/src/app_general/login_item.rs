#[derive(Clone, Copy, Default)]
pub(crate) enum LoginItem {
    #[default]
    Unavailable,
    Off,
    On,
    #[cfg(target_os = "macos")]
    NeedsApproval,
}

impl LoginItem {
    pub(crate) fn requested(self) -> bool {
        !matches!(self, Self::Unavailable | Self::Off)
    }
}

fn isolated() -> bool {
    crate::lite_mode()
        || crate::verification_run()
        || crate::version::isolated_environment(|key| std::env::var_os(key).is_some())
}

pub(crate) fn status() -> LoginItem {
    if isolated() { LoginItem::Unavailable } else { platform::status() }
}

pub(super) fn set_enabled(enabled: bool) -> Result<(), String> {
    if isolated() || matches!(platform::status(), LoginItem::Unavailable) {
        return Err(crate::native_strings::text("이 빌드에서는 로그인 항목을 바꿀 수 없어요").into_owned());
    }
    platform::set_enabled(enabled)
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::Retained;
    use objc2::runtime::AnyClass;
    use objc2_foundation::NSBundle;
    use objc2_service_management::{SMAppService, SMAppServiceStatus};

    use super::LoginItem;

    fn service() -> Option<Retained<SMAppService>> {
        use std::sync::OnceLock;
        static AVAILABLE: OnceLock<bool> = OnceLock::new();
        let available = AVAILABLE.get_or_init(|| {
            if !crate::chrome::is_bundled() || AnyClass::get(c"SMAppService").is_none() {
                return false;
            }
            // An ad-hoc development bundle has no signing team and cannot own a login item.
            let bundle = NSBundle::mainBundle().bundlePath();
            crate::proc::command("/usr/bin/codesign")
                .args(["-d", "--verbose=2", &bundle.to_string()])
                .output()
                .is_ok_and(|output| {
                    output.status.success() && String::from_utf8_lossy(&output.stderr).lines().any(|line| {
                        line.strip_prefix("TeamIdentifier=").is_some_and(|team| !team.is_empty() && team != "not set")
                    })
                })
        });
        available.then(|| unsafe { SMAppService::mainAppService() })
    }

    pub(super) fn status() -> LoginItem {
        let Some(service) = service() else { return LoginItem::Unavailable };
        match unsafe { service.status() } {
            SMAppServiceStatus::Enabled => LoginItem::On,
            SMAppServiceStatus::RequiresApproval => LoginItem::NeedsApproval,
            SMAppServiceStatus::NotRegistered => LoginItem::Off,
            _ => LoginItem::Unavailable,
        }
    }

    pub(super) fn set_enabled(enabled: bool) -> Result<(), String> {
        let service = service().ok_or_else(|| crate::native_strings::text("이 빌드에서는 로그인 항목을 바꿀 수 없어요").into_owned())?;
        if status().requested() == enabled {
            return Ok(());
        }
        let result = unsafe {
            if enabled { service.registerAndReturnError() } else { service.unregisterAndReturnError() }
        };
        result.map_err(|error| error.localizedDescription().to_string())
    }
}

#[cfg(windows)]
mod platform {
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use windows::core::w;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };

    use super::LoginItem;

    fn installed_exe() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let root = exe.ancestors().nth(2)?.to_str()?;
        kasa_socket::app_restart::valid_app_path("windows", root).then_some(exe)
    }

    const KEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const NAME: windows::core::PCWSTR = w!("Kasaterm");

    pub(super) fn status() -> LoginItem {
        if installed_exe().is_none() {
            return LoginItem::Unavailable;
        }
        let mut size = 0;
        let result = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, KEY.as_ptr(), NAME.as_ptr(), RRF_RT_REG_SZ,
                std::ptr::null_mut(), std::ptr::null_mut(), &mut size)
        };
        match result {
            ERROR_SUCCESS => LoginItem::On,
            ERROR_FILE_NOT_FOUND => LoginItem::Off,
            _ => LoginItem::Unavailable,
        }
    }

    pub(super) fn set_enabled(enabled: bool) -> Result<(), String> {
        let result = if enabled {
            let exe = installed_exe().ok_or_else(|| crate::native_strings::text("이 빌드에서는 로그인 항목을 바꿀 수 없어요").into_owned())?;
            let command = std::iter::once(u16::from(b'"'))
                .chain(exe.as_os_str().encode_wide())
                .chain([u16::from(b'"'), 0])
                .collect::<Vec<_>>();
            if command.len() > 261 {
                return Err(crate::native_strings::text("설치 경로가 너무 길어서 로그인 항목을 추가할 수 없어요").into_owned());
            }
            unsafe {
                RegSetKeyValueW(HKEY_CURRENT_USER, KEY.as_ptr(), NAME.as_ptr(), REG_SZ,
                    command.as_ptr().cast(), (command.len() * 2) as u32)
            }
        } else {
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY.as_ptr(), NAME.as_ptr()) }
        };
        if result == ERROR_SUCCESS || (!enabled && result == ERROR_FILE_NOT_FOUND) {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(result as i32).to_string())
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    pub(super) fn status() -> super::LoginItem { super::LoginItem::Unavailable }
    pub(super) fn set_enabled(_: bool) -> Result<(), String> { Ok(()) }
}
