use std::{
    env,
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    mem::ManuallyDrop,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Component, Path, PathBuf, Prefix},
    process::{Command, Stdio},
    ptr, thread,
    time::Duration,
};
use windows::{
    core::{Interface, GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::PROPERTYKEY,
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
                StructuredStorage::PROPVARIANT, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
                STGM_READ,
            },
            Variant::VT_LPWSTR,
        },
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW,
            PropertiesSystem::IPropertyStore, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT,
            SLGP_RAWPATH,
        },
    },
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE, HWND, POINT,
        RECT,
    },
    Globalization::GetUserDefaultUILanguage,
    Graphics::{
        Dwm::DwmSetWindowAttribute,
        Gdi::{GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    },
    Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG},
    Storage::FileSystem::{
        GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        FILE_SHARE_WRITE,
    },
    System::{
        LibraryLoader::{
            SetDefaultDllDirectories, SetDllDirectoryW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        },
        Threading::{CreateMutexW, OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    },
    UI::WindowsAndMessaging::{FindWindowW, GetCursorPos, MessageBoxW, MB_ICONERROR},
};
use winreg::{
    enums::{HKEY_CURRENT_USER, KEY_SET_VALUE},
    RegKey,
};

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WindowSplit";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVAL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const THEME_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const PRODUCT_NAME: &str = "WindowSplit";
const APP_USER_MODEL_ID: &str = "shrimpdev.WindowSplit";
const MAIN_EXE: &str = "WindowSplit.exe";
const LEGACY_EXE: &str = "winsplit.exe";
const SHORTCUT_FILE: &str = "WindowSplit.lnk";
const LEGACY_SHORTCUT_KO: &str = "윈도우스플릿.lnk";
const MAIN_CLASS: &str = "WinSplitMain";
const SETUP_MUTEX: &str = "Local\\WindowSplit.Setup.SingleInstance";
const DETACHED_PROCESS: u32 = 0x00000008;

pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire() -> Result<Self, i32> {
        let name = wide(OsStr::new(SETUP_MUTEX));
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        let err = unsafe { GetLastError() };
        if handle.is_null() {
            return Err(if err == ERROR_ACCESS_DENIED {
                1618
            } else {
                1603
            });
        }
        if err == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            return Err(1618);
        }
        Ok(Self(handle))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

pub fn close_browser(view: wry::WebView, context: wry::WebContext) {
    use wry::WebViewExtWindows;

    let mut pid = 0;
    let process = unsafe {
        view.webview()
            .BrowserProcessId(&mut pid)
            .ok()
            .and_then(|_| {
                let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
                (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle))
            })
    };
    drop(view);
    drop(context);
    if let Some(process) = process {
        unsafe {
            WaitForSingleObject(process.as_raw_handle(), 5000);
        }
    }
}

fn webview_override(key: &OsStr) -> bool {
    key.to_string_lossy()
        .to_ascii_uppercase()
        .starts_with("WEBVIEW2_")
}

pub fn harden() -> bool {
    unsafe {
        if SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) == 0
            || SetDllDirectoryW([0u16].as_ptr()) == 0
        {
            return false;
        }
    }
    for (key, _) in env::vars_os() {
        if webview_override(&key) {
            env::remove_var(key);
        }
    }
    true
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

pub fn message(title: &str, body: &str) {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(body.as_ref()).as_ptr(),
            wide(title.as_ref()).as_ptr(),
            MB_ICONERROR,
        );
    }
}

pub fn system_language() -> &'static str {
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x12 => "ko",
        0x04 => "zh",
        0x11 => "ja",
        _ => "en",
    }
}

pub fn dark_mode() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(THEME_KEY)
        .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme"))
        .unwrap_or(1)
        == 0
}

pub fn style_window(hwnd: HWND, dark: bool) {
    for (attribute, value) in [(33, 2i32), (20, i32::from(dark))] {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attribute,
                ptr::from_ref(&value).cast(),
                size_of::<i32>() as u32,
            );
        }
    }
}

pub fn work_area(monitor: Option<HMONITOR>) -> Option<RECT> {
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    unsafe {
        let monitor = monitor.unwrap_or_else(|| {
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
        });
        (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcWork)
    }
}

pub fn random_id() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    let status = unsafe {
        BCryptGenRandom(
            ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err(io::Error::other("BCryptGenRandom"));
    }
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

pub fn regular(file: &File) -> io::Result<bool> {
    let meta = file.metadata()?;
    Ok(meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}

fn pin_directory(path: &Path) -> io::Result<File> {
    let handle = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = handle.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("unsafe temporary directory"));
    }
    Ok(handle)
}

fn pin_parent(path: &Path) -> io::Result<Vec<File>> {
    let mut parts = path.components();
    let local =
        matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
    if !local
        || parts.next() != Some(Component::RootDir)
        || !parts.all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(io::Error::other("invalid temporary path"));
    }
    let mut chain: Vec<_> = path.ancestors().collect();
    let root = chain
        .pop()
        .ok_or_else(|| io::Error::other("missing drive"))?;
    if unsafe { GetDriveTypeW(wide(root.as_os_str()).as_ptr()) } != 3 {
        return Err(io::Error::other("expected fixed local storage"));
    }
    chain.into_iter().rev().map(pin_directory).collect()
}

fn user_temp_root() -> io::Result<PathBuf> {
    if let Some(local) = known_folder(&FOLDERID_LocalAppData) {
        let temp = local.join("Temp");
        if temp.is_dir() || fs::create_dir_all(&temp).is_ok() {
            return Ok(temp);
        }
    }
    Ok(env::temp_dir())
}

pub struct Scratch {
    path: PathBuf,
    pins: Vec<File>,
}

impl Scratch {
    pub fn create() -> io::Result<Self> {
        Self::under(&user_temp_root()?)
    }

    fn under(parent: &Path) -> io::Result<Self> {
        let mut pins = pin_parent(parent)?;
        let path = parent.join(format!("WindowSplitSetup-{}", random_id()?));
        fs::create_dir(&path)?;
        pins.push(pin_directory(&path)?);
        Ok(Self { path, pins })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let removed = |result: io::Result<()>| match result {
            Ok(()) => true,
            Err(error) => error.kind() == io::ErrorKind::NotFound,
        };
        for _ in 0..40 {
            if removed(fs::remove_file(self.path.join("setup.exe")))
                && removed(fs::remove_dir_all(self.path.join("WebView")))
            {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        self.pins.pop();
        let _ = fs::remove_dir(&self.path);
    }
}

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

fn read_hkcu_string(key: &str, name: &str) -> Option<String> {
    hkcu().open_subkey(key).ok()?.get_value(name).ok()
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0.cast()));
        path.filter(|p| p.is_absolute())
    }
}

pub fn default_install_dir() -> Option<PathBuf> {
    Some(
        known_folder(&FOLDERID_LocalAppData)?
            .join("Programs")
            .join(PRODUCT_NAME),
    )
}

pub fn install_dir() -> Option<PathBuf> {
    if let Some(previous) = read_hkcu_string(UNINSTALL_KEY, "InstallLocation") {
        let trimmed = previous.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_absolute() {
                return Some(p);
            }
        }
    }
    default_install_dir()
}

pub fn display_install_dir() -> String {
    let dir = install_dir();
    let default = default_install_dir();
    match (dir, default) {
        (Some(d), Some(def))
            if d.to_string_lossy()
                .eq_ignore_ascii_case(&def.to_string_lossy()) =>
        {
            r"%LocalAppData%\Programs\WindowSplit".to_string()
        }
        (Some(d), _) => d.to_string_lossy().into_owned(),
        (None, _) => r"%LocalAppData%\Programs\WindowSplit".to_string(),
    }
}

pub fn installed_exe() -> Option<PathBuf> {
    Some(install_dir()?.join(MAIN_EXE))
}

pub fn installed_version() -> Option<String> {
    let v = read_hkcu_string(UNINSTALL_KEY, "DisplayVersion")?;
    let trimmed = v.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub fn is_app_running() -> bool {
    let cls = wide(OsStr::new(MAIN_CLASS));
    unsafe { !FindWindowW(cls.as_ptr(), ptr::null()).is_null() }
}

fn matches_exe(registered: &str, target: &Path) -> bool {
    let trimmed = registered.trim().trim_end_matches('\0').trim();
    if trimmed.is_empty() {
        return false;
    }
    let extracted = if let Some(rest) = trimmed.strip_prefix('"') {
        let Some(end) = rest.find('"') else {
            return false;
        };
        if !rest[end + 1..].trim().is_empty() {
            return false;
        }
        &rest[..end]
    } else {
        trimmed
    };
    fn normalize(s: &str) -> &str {
        s.strip_prefix(r"\\?\").unwrap_or(s)
    }
    let norm_ext = normalize(extracted);
    if norm_ext.eq_ignore_ascii_case(normalize(&target.to_string_lossy())) {
        return true;
    }
    if let Some(parent) = target.parent() {
        let legacy = parent.join(LEGACY_EXE);
        if norm_ext.eq_ignore_ascii_case(normalize(&legacy.to_string_lossy())) {
            return true;
        }
    }
    false
}

pub fn existing_autostart() -> bool {
    let Some(registered) = read_hkcu_string(RUN_KEY, PRODUCT_NAME) else {
        return false;
    };
    let Some(exe) = installed_exe() else {
        return false;
    };
    let approval = hkcu()
        .open_subkey(APPROVAL_KEY)
        .and_then(|k| k.get_raw_value(PRODUCT_NAME));
    !approval.is_ok_and(|v| matches!(v.bytes.first(), Some(3 | 7)))
        && matches_exe(&registered, &exe)
}

pub fn set_autostart(exe: &Path, enable: bool) -> io::Result<()> {
    if let Some(value) = read_hkcu_string(RUN_KEY, PRODUCT_NAME) {
        if !value.is_empty() && !matches_exe(&value, exe) {
            return if enable {
                Err(io::ErrorKind::AlreadyExists.into())
            } else {
                Ok(())
            };
        }
    }
    let remove = |key| match hkcu()
        .open_subkey_with_flags(key, KEY_SET_VALUE)
        .and_then(|k| k.delete_value(PRODUCT_NAME))
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    };
    if enable {
        hkcu()
            .create_subkey(RUN_KEY)?
            .0
            .set_value(PRODUCT_NAME, &format!("\"{}\"", exe.display()))?;
    } else {
        remove(RUN_KEY)?;
    }
    remove(APPROVAL_KEY)
}

struct ComGuard(bool);
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn initialize_com() -> io::Result<ComGuard> {
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let initialized = hr.0 == 0 || hr.0 == 1;
    if !initialized && hr.0 != -2147417850i32 {
        return Err(io::Error::other(format!("CoInitializeEx failed: {hr:?}")));
    }
    Ok(ComGuard(initialized))
}

fn owned_shortcut(path: &Path, exe: &Path) -> io::Result<bool> {
    let _guard = initialize_com()?;
    let path_w = wide(path.as_os_str());
    let mut target = vec![0u16; 32768];
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io::Error::other)?;
        let persist: IPersistFile = link.cast().map_err(io::Error::other)?;
        persist
            .Load(PCWSTR(path_w.as_ptr()), STGM_READ)
            .map_err(io::Error::other)?;
        link.GetPath(&mut target, ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .map_err(io::Error::other)?;
    }
    let end = target.iter().position(|c| *c == 0).unwrap_or(target.len());
    let found = String::from_utf16_lossy(&target[..end]);
    Ok(matches_exe(&found, exe))
}

pub fn existing_desktop_shortcut() -> bool {
    let Some(exe) = installed_exe() else {
        return false;
    };
    known_folder(&FOLDERID_Desktop).is_some_and(|d| {
        owned_shortcut(&d.join(SHORTCUT_FILE), &exe).unwrap_or(false)
            || owned_shortcut(&d.join(LEGACY_SHORTCUT_KO), &exe).unwrap_or(false)
    })
}

fn create_shortcut(link_path: &Path, target_exe: &Path) -> io::Result<()> {
    let _guard = initialize_com()?;
    let target_w = wide(target_exe.as_os_str());
    let workdir_w = wide(
        target_exe
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .as_os_str(),
    );
    let desc_w = wide(OsStr::new(PRODUCT_NAME));
    let link_w = wide(link_path.as_os_str());

    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| io::Error::other(e.to_string()))?;
        link.SetPath(PCWSTR(target_w.as_ptr()))
            .map_err(|e| io::Error::other(e.to_string()))?;
        link.SetWorkingDirectory(PCWSTR(workdir_w.as_ptr()))
            .map_err(|e| io::Error::other(e.to_string()))?;
        link.SetDescription(PCWSTR(desc_w.as_ptr()))
            .map_err(|e| io::Error::other(e.to_string()))?;
        link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0)
            .map_err(|e| io::Error::other(e.to_string()))?;

        if let Ok(store) = link.cast::<IPropertyStore>() {
            let key = PROPERTYKEY {
                fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
                pid: 5,
            };
            let mut app_id_w = wide(OsStr::new(APP_USER_MODEL_ID));
            let mut variant = ManuallyDrop::new(PROPVARIANT::default());
            let inner = &mut *variant.Anonymous.Anonymous;
            inner.vt = VT_LPWSTR;
            inner.Anonymous.pwszVal = PWSTR(app_id_w.as_mut_ptr());
            let _ = store.SetValue(&key, &*variant);
            let _ = store.Commit();
        }

        let persist: IPersistFile = link.cast().map_err(|e| io::Error::other(e.to_string()))?;
        persist
            .Save(PCWSTR(link_w.as_ptr()), true)
            .map_err(|e| io::Error::other(e.to_string()))?;
    }
    Ok(())
}

fn sync_shortcut(path: &Path, exe: &Path, enabled: bool) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(info) => {
            if !info.is_file()
                || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || !owned_shortcut(path, exe).unwrap_or(false)
            {
                return if enabled {
                    Err(io::ErrorKind::AlreadyExists.into())
                } else {
                    Ok(())
                };
            }
            if !enabled {
                return fs::remove_file(path);
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if enabled {
        create_shortcut(path, exe)
    } else {
        Ok(())
    }
}

pub fn apply_shortcuts(exe: &Path, desktop_shortcut: bool) -> io::Result<()> {
    let start_menu = known_folder(&FOLDERID_Programs)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Start Menu folder unavailable"))?;
    let _ = fs::remove_file(start_menu.join(LEGACY_SHORTCUT_KO));
    sync_shortcut(&start_menu.join(SHORTCUT_FILE), exe, true)?;
    match known_folder(&FOLDERID_Desktop) {
        Some(d) => {
            let _ = fs::remove_file(d.join(LEGACY_SHORTCUT_KO));
            sync_shortcut(&d.join(SHORTCUT_FILE), exe, desktop_shortcut)
        }
        None if !desktop_shortcut => Ok(()),
        None => Err(io::ErrorKind::NotFound.into()),
    }
}

pub fn launch_app(exe: &Path) -> io::Result<()> {
    let mut cmd = Command::new(exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.creation_flags(DETACHED_PROCESS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_all_environment_override_names() {
        for name in [
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "WebView2_Additional_Browser_Arguments",
            "WEBVIEW2_",
        ] {
            assert!(webview_override(name.as_ref()));
        }
        assert!(!webview_override("SAFE_WEBVIEW2_NAME".as_ref()));
    }

    #[test]
    fn stage_parent_is_local_and_pinned() {
        for path in [
            r"relative",
            r"\\server\share",
            r"C:\one\..\two",
            r"\\?\C:\Windows",
        ] {
            assert!(pin_parent(Path::new(path)).is_err());
        }
        let outer = Scratch::create().unwrap();
        let child = Scratch::under(outer.path()).unwrap();
        let path = child.path().to_owned();
        assert!(fs::rename(&path, outer.path().join("swapped")).is_err());
        drop(child);
        assert!(!path.exists());
    }

    #[test]
    fn matches_current_and_legacy_exe_entries() {
        let exe = Path::new(r"C:\Users\u\AppData\Local\Programs\WindowSplit\WindowSplit.exe");
        assert!(matches_exe(
            r#""C:\Users\u\AppData\Local\Programs\WindowSplit\WindowSplit.exe""#,
            exe
        ));
        assert!(matches_exe(
            r#""C:\Users\u\AppData\Local\Programs\WindowSplit\winsplit.exe""#,
            exe
        ));
        assert!(!matches_exe(r#""C:\Other\WindowSplit.exe""#, exe));
        assert!(!matches_exe(
            r#""C:\Users\u\AppData\Local\Programs\WindowSplit\WindowSplit.exe" --evil"#,
            exe
        ));
    }
}
