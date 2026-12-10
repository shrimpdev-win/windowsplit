//! 표시 언어. 설정의 `language`가 "auto"(기본)면 Windows 표시 언어를 따르고,
//! "ko" | "en" | "zh" | "ja"면 그 언어로 고정한다. 지원하지 않는 시스템 언어는 영어로 보여준다.
//! 편집기 화면(HTML)의 문구는 ui/i18n.js에 따로 있다.

use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// 문구 표의 열 순서와 같다.
pub const CODES: [&str; 4] = ["ko", "en", "zh", "ja"];
/// 언어 선택 메뉴에 보여줄 이름(각 언어 자신의 표기).
pub const NAMES: [&str; 4] = ["한국어", "English", "中文", "日本語"];

static CURRENT: AtomicU8 = AtomicU8::new(1);

/// Windows 표시 언어의 번호(`CODES` 기준). 지원하지 않는 언어면 영어.
pub fn system() -> usize {
    index_of_langid(unsafe { GetUserDefaultUILanguage() })
}

/// LANGID의 주 언어(아래 10비트)로 고른다. 중국어는 간체·번체 구분 없이 "zh"다.
fn index_of_langid(id: u16) -> usize {
    match id & 0x3FF {
        0x12 => 0,
        0x04 => 2,
        0x11 => 3,
        _ => 1,
    }
}

/// 설정값("auto", "ko", …)을 언어 번호로 바꾼다. 모르는 값은 시스템 언어.
pub fn resolve(setting: &str) -> usize {
    let wanted = setting.trim().to_ascii_lowercase();
    CODES
        .iter()
        .position(|c| *c == wanted)
        .unwrap_or_else(system)
}

/// 지금부터 쓸 언어를 정한다.
pub fn set(setting: &str) {
    CURRENT.store(resolve(setting) as u8, Ordering::Relaxed);
}

pub fn current() -> usize {
    CURRENT.load(Ordering::Relaxed) as usize
}

/// 문구의 `{0}`, `{1}` … 자리에 값을 넣는다.
pub fn fill(text: &str, args: &[&str]) -> String {
    let mut out = text.to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}

/// 화면에 보이는 문구. 번역은 `M::all`에 [한국어, 영어, 중국어, 일본어] 순으로 둔다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum M {
    AppName,
    EditorTitle,
    AlreadyRunning,
    UsingDefaults,
    Running,
    BundleResult,
    MenuLaunch,
    MenuLaunchMonitor,
    MenuCapture,
    MenuMonitor,
    MenuEdit,
    MenuAutostart,
    MenuLaunchOnStart,
    MenuLanguage,
    MenuLanguageSystem,
    MenuDragKey,
    MenuDragNone,
    MenuExit,
    AutostartFailed,
    EditorOpen,
    Reloaded,
    KeepingOld,
    HotkeysFailed,
    CaptureNone,
    CaptureSaved,
    CaptureItem,
    MonitorMissing,
    MonitorMissingItem,
    NoApps,
    EditorFailed,
    EditorWindowFailed,
    EditorViewFailed,
    BrowsePrograms,
    BrowseAll,
    ConfigFormat,
    ConfigRead,
    ConfigWrite,
    ConfigNoTemplates,
    ConfigNoZones,
    ConfigZoneRange,
    DefaultHalves,
    DefaultThirds,
    DefaultBundle,
    BundleBusy,
    ConfigBackedUp,
    AdminWindow,
    DragWith,
    DragPlain,
    NotSavedUnread,
}

impl M {
    const fn all(self) -> [&'static str; 4] {
        match self {
            // 프로그램 이름은 모든 언어에서 같게 둔다(시작 메뉴·설정 앱·작업 관리자에서 같은 이름으로 검색되도록).
            M::AppName => ["WindowSplit", "WindowSplit", "WindowSplit", "WindowSplit"],
            M::EditorTitle => [
                "WindowSplit - 템플릿 편집",
                "WindowSplit - Edit Templates",
                "WindowSplit - 编辑模板",
                "WindowSplit - テンプレートの編集",
            ],
            M::AlreadyRunning => [
                "이미 실행 중입니다. 트레이 아이콘을 확인하세요.",
                "Already running. Look for the tray icon.",
                "程序已在运行，请查看托盘图标。",
                "すでに実行中です。トレイアイコンを確認してください。",
            ],
            M::UsingDefaults => [
                "{0}\n기본 설정으로 실행합니다.",
                "{0}\nRunning with default settings.",
                "{0}\n将使用默认设置运行。",
                "{0}\n既定の設定で実行します。",
            ],
            M::Running => [
                "실행 중입니다. 트레이 아이콘에서 템플릿을 고르세요.",
                "Running. Pick a template from the tray icon.",
                "正在运行。请从托盘图标选择模板。",
                "実行中です。トレイアイコンからテンプレートを選んでください。",
            ],
            M::BundleResult => [
                "앱 묶음: {0}개 배치, {1}개는 창을 찾지 못했습니다.\n템플릿 편집에서 앱 경로와 창 제목 조건을 확인하세요.",
                "App bundle: {0} placed, {1} window(s) not found.\nCheck the app paths and title filters in Edit templates.",
                "应用组合：已排列 {0} 个，{1} 个未找到窗口。\n请在“编辑模板”中检查应用路径和窗口标题条件。",
                "アプリセット: {0} 個を配置、{1} 個はウィンドウが見つかりませんでした。\n「テンプレートを編集」でアプリのパスとタイトル条件を確認してください。",
            ],
            M::MenuLaunch => ["앱 묶음 실행", "Launch app bundle", "启动应用组合", "アプリセットを起動"],
            M::MenuLaunchMonitor => [
                "이 모니터의 앱 묶음 실행",
                "Launch this monitor's app bundle",
                "启动此显示器的应用组合",
                "このモニターのアプリセットを起動",
            ],
            M::MenuCapture => [
                "지금 배치된 앱을 이 템플릿에 저장",
                "Save the current window layout to this template",
                "将当前排列的应用保存到此模板",
                "現在配置されているアプリをこのテンプレートに保存",
            ],
            M::MenuMonitor => ["모니터 {0}:  {1}", "Monitor {0}:  {1}", "显示器 {0}:  {1}", "モニター {0}:  {1}"],
            M::MenuEdit => ["템플릿 편집...", "Edit templates...", "编辑模板...", "テンプレートを編集..."],
            M::MenuAutostart => [
                "Windows 시작 시 자동 실행",
                "Start with Windows",
                "开机时自动启动",
                "Windows の起動時に自動実行",
            ],
            M::MenuLaunchOnStart => [
                "켜질 때 앱 묶음도 실행",
                "Also launch app bundles at startup",
                "启动时同时启动应用组合",
                "起動時にアプリセットも起動",
            ],
            M::MenuLanguage => ["언어 (Language)", "Language", "语言 (Language)", "言語 (Language)"],
            M::MenuLanguageSystem => ["시스템 언어", "System language", "系统语言", "システムの言語"],
            // 드래그 배치 키 메뉴. README와 설치 프로그램이 이 이름을 그대로 쓴다.
            M::MenuDragKey => ["드래그 배치 키", "Drag placement key", "拖动放置键", "ドラッグ配置キー"],
            M::MenuDragNone => ["키 없이 (항상 표시)", "No key (always show)", "无需按键（始终显示）", "キーなし（常に表示）"],
            M::MenuExit => ["종료", "Exit", "退出", "終了"],
            M::AutostartFailed => [
                "자동 실행 설정을 바꾸지 못했습니다.",
                "Could not change the autostart setting.",
                "无法更改自动启动设置。",
                "自動実行の設定を変更できませんでした。",
            ],
            M::EditorOpen => [
                "템플릿 편집기가 열려 있습니다. 편집기를 닫으면 자동으로 반영됩니다.",
                "The template editor is open. Changes apply when you close it.",
                "模板编辑器已打开。关闭编辑器后会自动生效。",
                "テンプレートエディターが開いています。閉じると自動的に反映されます。",
            ],
            M::Reloaded => ["설정을 다시 읽었습니다.", "Settings reloaded.", "已重新读取设置。", "設定を再読み込みしました。"],
            M::KeepingOld => [
                "{0}\n기존 설정을 유지합니다.",
                "{0}\nKeeping the previous settings.",
                "{0}\n将保留原有设置。",
                "{0}\n以前の設定を維持します。",
            ],
            M::HotkeysFailed => [
                "등록하지 못한 단축키: {0}\n다른 프로그램이 쓰고 있을 수 있습니다. 템플릿 편집에서 다른 키로 바꾸세요.",
                "Hotkeys that could not be registered: {0}\nAnother program may be using them. Choose other keys in Edit templates.",
                "无法注册的快捷键：{0}\n可能已被其他程序占用。请在“编辑模板”中改用其他按键。",
                "登録できなかったショートカット: {0}\n他のプログラムが使用している可能性があります。「テンプレートを編集」で別のキーに変更してください。",
            ],
            M::CaptureNone => [
                "'{0}' 템플릿의 영역에 배치된 창을 찾지 못했습니다.\n먼저 {1}나 단축키로 창을 영역에 놓아 주세요.",
                "No windows are placed in the zones of '{0}'.\nPlace windows into zones first with {1} or a hotkey.",
                "在模板“{0}”的区域中未找到已排列的窗口。\n请先用 {1} 或快捷键把窗口放入区域。",
                "テンプレート「{0}」のゾーンに配置されたウィンドウが見つかりません。\n先に {1} かショートカットでウィンドウをゾーンに置いてください。",
            ],
            M::CaptureSaved => [
                "'{0}'에 저장했습니다: {1}",
                "Saved to '{0}': {1}",
                "已保存到“{0}”：{1}",
                "「{0}」に保存しました: {1}",
            ],
            M::CaptureItem => ["{0}번 {1}", "#{0} {1}", "{0} 号 {1}", "{0} 番 {1}"],
            M::MonitorMissing => [
                "지정한 모니터가 연결되지 않아 앱 묶음을 실행하지 않았습니다: {0}",
                "App bundles were not launched because their monitor is not connected: {0}",
                "指定的显示器未连接，未启动应用组合：{0}",
                "指定したモニターが接続されていないため、アプリセットを起動しませんでした: {0}",
            ],
            M::MonitorMissingItem => ["'{0}'(모니터 {1})", "'{0}' (monitor {1})", "“{0}”（显示器 {1}）", "「{0}」(モニター {1})"],
            M::NoApps => [
                "'{0}' 템플릿에는 지정된 앱이 없습니다.",
                "The template '{0}' has no apps assigned.",
                "模板“{0}”中没有指定应用。",
                "テンプレート「{0}」にはアプリが指定されていません。",
            ],
            M::EditorFailed => [
                "편집기를 열 수 없습니다: {0}",
                "Could not open the editor: {0}",
                "无法打开编辑器：{0}",
                "エディターを開けません: {0}",
            ],
            M::EditorWindowFailed => [
                "편집기 창을 만들 수 없습니다: {0}",
                "Could not create the editor window: {0}",
                "无法创建编辑器窗口：{0}",
                "エディターのウィンドウを作成できません: {0}",
            ],
            M::EditorViewFailed => [
                "편집 화면을 띄울 수 없습니다 (WebView2 필요): {0}\nWebView2 런타임 설치: https://developer.microsoft.com/microsoft-edge/webview2/",
                "Could not show the editor (WebView2 is required): {0}\nInstall the WebView2 Runtime: https://developer.microsoft.com/microsoft-edge/webview2/",
                "无法显示编辑界面（需要 WebView2）：{0}\n安装 WebView2 运行时：https://developer.microsoft.com/microsoft-edge/webview2/",
                "編集画面を表示できません (WebView2 が必要です): {0}\nWebView2 ランタイムのインストール: https://developer.microsoft.com/microsoft-edge/webview2/",
            ],
            M::BrowsePrograms => ["프로그램 (*.exe)", "Programs (*.exe)", "程序 (*.exe)", "プログラム (*.exe)"],
            M::BrowseAll => ["모든 파일 (*.*)", "All files (*.*)", "所有文件 (*.*)", "すべてのファイル (*.*)"],
            M::ConfigFormat => [
                "설정 파일 형식 오류: {0}",
                "Invalid settings file: {0}",
                "设置文件格式错误：{0}",
                "設定ファイルの形式エラー: {0}",
            ],
            M::ConfigRead => [
                "설정 파일을 읽을 수 없습니다: {0}",
                "Could not read the settings file: {0}",
                "无法读取设置文件：{0}",
                "設定ファイルを読み込めません: {0}",
            ],
            M::ConfigWrite => [
                "설정 파일을 쓸 수 없습니다: {0}",
                "Could not write the settings file: {0}",
                "无法写入设置文件：{0}",
                "設定ファイルを書き込めません: {0}",
            ],
            M::ConfigNoTemplates => [
                "템플릿이 하나도 없습니다.",
                "There are no templates.",
                "没有任何模板。",
                "テンプレートがありません。",
            ],
            M::ConfigNoZones => [
                "템플릿 '{0}'에 영역이 없습니다",
                "The template '{0}' has no zones",
                "模板“{0}”中没有区域",
                "テンプレート「{0}」にゾーンがありません",
            ],
            M::ConfigZoneRange => [
                "템플릿 '{0}'의 {1}번 영역이 0~1 범위를 벗어났습니다",
                "Zone {1} of the template '{0}' is outside the 0-1 range",
                "模板“{0}”的 {1} 号区域超出了 0~1 的范围",
                "テンプレート「{0}」のゾーン {1} が 0~1 の範囲外です",
            ],
            M::DefaultHalves => ["좌우 2분할", "Two halves", "左右两分", "左右 2 分割"],
            M::DefaultThirds => ["3분할 (넓은 가운데)", "Three columns (wide center)", "三分（中间较宽）", "3 分割 (中央広め)"],
            M::DefaultBundle => ["작업 묶음 (예시)", "Work bundle (example)", "工作组合（示例）", "作業セット (例)"],
            M::BundleBusy => [
                "앱 묶음을 실행하는 중입니다. 끝난 뒤에 다시 실행하세요.",
                "An app bundle is already launching. Try again when it finishes.",
                "正在启动应用组合。请在完成后再试。",
                "アプリセットを起動中です。終わってからもう一度実行してください。",
            ],
            M::ConfigBackedUp => [
                "{0}\n원래 파일은 여기에 보관했습니다: {1}",
                "{0}\nThe original file was kept here: {1}",
                "{0}\n原文件已保存在：{1}",
                "{0}\n元のファイルはここに保存しました: {1}",
            ],
            M::AdminWindow => [
                "'{0}' 창은 관리자 권한으로 실행되어 옮길 수 없습니다.\n이런 창도 옮기려면 WindowSplit을 관리자 권한으로 실행하세요.",
                "'{0}' is running as administrator, so it cannot be moved.\nTo move such windows, run WindowSplit as administrator.",
                "“{0}”以管理员身份运行，无法移动。\n如需移动此类窗口，请以管理员身份运行 WindowSplit。",
                "「{0}」は管理者として実行されているため移動できません。\nこのようなウィンドウも移動するには、WindowSplit を管理者として実行してください。",
            ],
            // 배치 안내에 쓰는 드래그 방법. {0}은 수정키(Shift, Ctrl, Alt).
            M::DragWith => ["{0}+드래그", "{0}+drag", "{0}+拖动", "{0}+ドラッグ"],
            M::DragPlain => ["드래그", "dragging", "拖动", "ドラッグ"],
            // 설정 파일을 읽지 못한 채 트레이에서 설정을 바꿨을 때. {0}은 읽기 오류.
            M::NotSavedUnread => [
                "{0}\n파일 안의 설정을 지우지 않도록 저장하지 않았습니다. 바꾼 내용은 이번 실행에만 적용됩니다.",
                "{0}\nThe change was not saved, so the settings in that file are not overwritten. It applies only until WindowSplit exits.",
                "{0}\n为避免覆盖该文件中的设置，未保存此更改。更改仅在本次运行期间有效。",
                "{0}\nファイル内の設定を上書きしないよう、保存しませんでした。変更は今回の実行中だけ有効です。",
            ],
        }
    }

    /// 지금 언어의 문구.
    pub fn text(self) -> &'static str {
        self.all()[current()]
    }

    /// 지금 언어의 문구에 값을 채운 것.
    pub fn with(self, args: &[&str]) -> String {
        fill(self.text(), args)
    }

    /// 모든 언어의 문구(다른 언어로 떠 있는 창을 제목으로 찾을 때 쓴다).
    pub fn every(self) -> [&'static str; 4] {
        self.all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_language_maps_to_a_supported_one() {
        assert_eq!(index_of_langid(0x0412), 0); // ko-KR
        assert_eq!(index_of_langid(0x0409), 1); // en-US
        assert_eq!(index_of_langid(0x0804), 2); // zh-CN
        assert_eq!(index_of_langid(0x0404), 2); // zh-TW
        assert_eq!(index_of_langid(0x0411), 3); // ja-JP
        assert_eq!(index_of_langid(0x0407), 1); // 독일어 → 영어
    }

    #[test]
    fn setting_overrides_the_system_language() {
        assert_eq!(resolve("ja"), 3);
        assert_eq!(resolve(" EN "), 1);
        assert_eq!(resolve("auto"), system());
        assert_eq!(resolve("xx"), system());
    }

    #[test]
    fn program_name_is_the_same_in_every_language() {
        assert_eq!(M::AppName.every(), ["WindowSplit"; 4]);
        for title in M::EditorTitle.every() {
            assert!(title.starts_with("WindowSplit - "), "{title}");
        }
    }

    #[test]
    fn placeholders_are_filled_in_any_order() {
        assert_eq!(fill("{1} / {0} / {1}", &["a", "b"]), "b / a / b");
    }
}
