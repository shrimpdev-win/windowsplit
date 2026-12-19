//! 표시 언어. 설정의 `language`가 "auto"(기본)면 Windows 표시 언어를 따르고,
//! "ko" | "en" | "zh" | "ja"면 그 언어로 고정한다. 지원하지 않는 시스템 언어는 영어로 보여준다.
//! 편집기 화면(HTML)의 문구는 ui/i18n.js에 따로 있다.

use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// 문구 표의 열 순서와 같다.
pub const CODES: [&str; 4] = ["ko", "en", "zh", "ja"];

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
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((prefix, tail)) = rest.split_once('{') {
        out.push_str(prefix);
        let n = tail.bytes().take_while(u8::is_ascii_digit).count();
        if tail.as_bytes().get(n) == Some(&b'}') && (n == 1 || !tail.starts_with('0')) {
            if let Some(value) = tail[..n].parse::<usize>().ok().and_then(|i| args.get(i)) {
                out.push_str(value);
                rest = &tail[n + 1..];
                continue;
            }
        }
        out.push('{');
        rest = tail;
    }
    out.push_str(rest);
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
    MenuAutostart,
    MenuLaunchOnStart,
    MenuDragKey,
    MenuDragOff,
    MenuDragAlwaysShort,
    MenuDragComboHint,
    MenuMonitorShort,
    MenuLaunchShort,
    MenuCaptureShort,
    MenuLanguageShort,
    MenuLanguageAutoShort,
    MenuEditShort,
    MenuExit,
    AutostartFailed,
    EditorOpen,
    Reloaded,
    KeepingOld,
    HotkeysFailed,
    CaptureNone,
    CaptureNoneNoDrag,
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
    ConfigBackupFailed,
    ConfigGap,
    ConfigMonitor,
    ConfigDuplicate,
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
            // 드래그 배치 키 팝오버. README와 설치 프로그램이 이 이름을 그대로 쓴다.
            M::MenuDragKey => ["드래그 배치 키", "Drag placement key", "拖动放置键", "ドラッグ配置キー"],
            M::MenuDragOff => ["사용 안 함", "Off", "关闭", "オフ"],
            M::MenuDragAlwaysShort => ["항상", "Always", "始终", "常に"],
            M::MenuDragComboHint => [
                "Shift·Ctrl·Alt를 여러 개 묶어 조합할 수 있어요",
                "Combine Shift, Ctrl, and Alt keys",
                "可同时组合 Shift、Ctrl、Alt 按键",
                "Shift・Ctrl・Alt は複数組み合わせ可",
            ],
            M::MenuMonitorShort => ["모니터 {0}", "Monitor {0}", "显示器 {0}", "モニター {0}"],
            M::MenuLaunchShort => ["앱 묶음 실행", "Launch apps", "启动应用组合", "アプリ起動"],
            M::MenuCaptureShort => ["현재 배치 저장", "Save layout", "保存当前布局", "現在を保存"],
            M::MenuLanguageShort => ["언어", "Language", "语言", "言語"],
            M::MenuLanguageAutoShort => ["자동", "Auto", "自动", "自動"],
            M::MenuEditShort => ["템플릿 편집", "Edit templates", "编辑模板", "テンプレート編集"],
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
            M::CaptureNoneNoDrag => [
                "'{0}' 템플릿의 영역에 배치된 창을 찾지 못했습니다.\n먼저 단축키로 창을 영역에 놓아 주세요.",
                "No windows are placed in the zones of '{0}'.\nPlace windows into zones first with a hotkey.",
                "在模板“{0}”的区域中未找到已排列的窗口。\n请先用快捷键把窗口放入区域。",
                "テンプレート「{0}」のゾーンに配置されたウィンドウが見つかりません。\n先にショートカットでウィンドウをゾーンに置いてください。",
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
            M::ConfigBackupFailed => [
                "{0}\n원본을 백업하지 못해 설정을 저장하지 않았습니다.",
                "{0}\nSettings were not saved because the original file could not be backed up.",
                "{0}\n无法备份原文件，未保存设置。",
                "{0}\n元のファイルをバックアップできなかったため、設定を保存しませんでした。",
            ],
            M::ConfigGap => [
                "영역 간격은 0~{0}px로 지정하세요.",
                "The gap must be between 0 and {0} px.",
                "区域间距须为 0 到 {0} 像素。",
                "ゾーンの間隔は 0 ～ {0} px で指定してください。",
            ],
            M::ConfigMonitor => [
                "템플릿 '{0}'의 모니터 번호는 1 이상이어야 합니다.",
                "Monitor numbers for template '{0}' start at 1.",
                "模板“{0}”的显示器编号从 1 开始。",
                "テンプレート「{0}」のモニター番号は 1 から始まります。",
            ],
            M::ConfigDuplicate => [
                "템플릿 이름 '{0}'이 중복됩니다.",
                "The template name '{0}' is already in use.",
                "模板名称“{0}”已被使用。",
                "テンプレート名「{0}」はすでに使われています。",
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
    fn values_are_never_parsed_as_placeholders() {
        assert_eq!(
            fill("한글 {0} {1} {9} {n} {{1}} {", &["{1}", "yes"]),
            "한글 {1} yes {9} {n} {yes} {"
        );
        assert_eq!(fill("{10} {00}", &["ok"; 11]), "ok {00}");
    }

    #[test]
    fn placeholders_are_filled_in_any_order() {
        assert_eq!(fill("{1} / {0} / {1}", &["a", "b"]), "b / a / b");
    }
}
