//! Installer copy, palette and the small pixel-art mark.

use windows::Win32::Globalization::GetUserDefaultUILanguage;

pub const WINDOW_BG: u32 = color(0x131415);
pub const SURFACE: u32 = color(0x1B1C1D);
pub const ELEVATED: u32 = color(0x242526);
pub const FAINT_LINE: u32 = color(0x353330);
pub const STRONG_LINE: u32 = color(0x77716A);
pub const TEXT: u32 = color(0xEEE8DE);
pub const MUTED: u32 = color(0xB4ADA3);
pub const GREEN: u32 = color(0xA0E4BC);
pub const GREEN_BG: u32 = color(0x22372F);
pub const GREEN_HOVER: u32 = color(0x2A4639);
pub const COPPER: u32 = color(0xFFB980);
pub const RED: u32 = color(0xF09893);

const fn color(hex: u32) -> u32 {
    ((hex >> 16) & 0xff) | (hex & 0xff00) | ((hex & 0xff) << 16)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
    Ja,
}

pub fn detect_language() -> Lang {
    // SAFETY: GetUserDefaultUILanguage takes no arguments and always succeeds.
    let id = unsafe { GetUserDefaultUILanguage() };
    match id & 0x3ff {
        0x04 => Lang::Zh,
        0x11 => Lang::Ja,
        _ => Lang::En,
    }
}

pub struct Strings {
    pub install_title: &'static str,
    pub install_sub: &'static str,
    pub install_dir: &'static str,
    pub browse: &'static str,
    pub desktop: &'static str,
    pub note: &'static str,
    pub steps: [&'static str; 3],
    pub install_button: &'static str,
    pub cancel_button: &'static str,
    pub close_button: &'static str,
    pub launch_button: &'static str,
    pub license_button: &'static str,
    pub license_title: &'static str,
    pub back_button: &'static str,
    pub agree_label: &'static str,
    pub agree_required: &'static str,
    pub installing_title: &'static str,
    pub installing_note: &'static str,
    pub stages: [&'static str; 5],
    pub done_title: &'static str,
    pub done_fmt: &'static str,
    pub failed_title: &'static str,
    pub failed_fmt: &'static str,
    pub failed_os: &'static str,
    pub failed_no_code: &'static str,
    pub blocked_title: &'static str,
    pub blocked_body: &'static str,
    pub missing_title: &'static str,
    pub missing_body: &'static str,
    pub browse_title: &'static str,
    pub dir_empty: &'static str,
    pub dir_quotes: &'static str,
    pub dir_invalid: &'static str,
}

impl Strings {
    pub fn done(&self, version: &str, dir: &str) -> String {
        self.done_fmt
            .replace("{version}", version)
            .replace("{dir}", dir)
    }

    pub fn failed(&self, code: Option<i32>) -> String {
        match code {
            Some(3) => self.failed_os.to_owned(),
            Some(code) => self.failed_fmt.replace("{code}", &code.to_string()),
            None => self.failed_no_code.to_owned(),
        }
    }
}

static EN: Strings = Strings {
    install_title: "Install Cuprum",
    install_sub: "Choose where to install and how to add shortcuts.",
    install_dir: "Install location",
    browse: "Browse…",
    desktop: "Create a desktop shortcut",
    note: "Installs for the current user only; administrator rights are not required.\nRequires Windows 10 version 1809 or later.",
    steps: ["Options", "Install", "Done"],
    install_button: "Install",
    cancel_button: "Cancel",
    close_button: "Close",
    launch_button: "Launch Cuprum",
    license_button: "AGPL",
    license_title: "License · AGPL-3.0-or-later",
    back_button: "Back",
    agree_label: "I have read and agree to the AGPL-3.0-or-later license.",
    agree_required: "Read and agree to the AGPL license before installing.",
    installing_title: "Installing Cuprum",
    installing_note: "Keep this window open until installation finishes.",
    stages: [
        "Preparing install folder…",
        "Copying program files…",
        "Copying resources…",
        "Writing shortcuts and registry…",
        "Finishing…",
    ],
    done_title: "Installation complete",
    done_fmt: "Cuprum {version} was installed to\n{dir}",
    failed_title: "Installation failed",
    failed_fmt: "The installer returned error code {code}. Close Cuprum and try again.",
    failed_os: "Cuprum requires Windows 10 version 1809 (build 17763) or later.",
    failed_no_code: "The installer could not start. Close Cuprum and try again.",
    blocked_title: "Uninstall the old version first",
    blocked_body: "An older Inno Setup installation of Cuprum was found. Uninstall it from Settings > Installed apps, then run this installer again.",
    missing_title: "Installer payload missing",
    missing_body: "The embedded installer core is missing. Download the setup package again.",
    browse_title: "Choose the Cuprum install folder",
    dir_empty: "Enter an install location.",
    dir_quotes: "The install location cannot contain quotes.",
    dir_invalid: "Enter a full Windows path, for example C:\\Users\\you\\AppData\\Local\\Programs\\Cuprum.",
};

static ZH: Strings = Strings {
    install_title: "安装 Cuprum",
    install_sub: "选择安装位置和快捷方式选项。",
    install_dir: "安装位置",
    browse: "浏览…",
    desktop: "创建桌面快捷方式",
    note: "仅为当前用户安装，不需要管理员权限。\n需要 Windows 10 1809 或更高版本。",
    steps: ["选项", "安装", "完成"],
    install_button: "安装",
    cancel_button: "取消",
    close_button: "关闭",
    launch_button: "启动 Cuprum",
    license_button: "AGPL",
    license_title: "许可协议 · AGPL-3.0-or-later",
    back_button: "返回",
    agree_label: "我已阅读并同意 AGPL-3.0-or-later 许可协议。",
    agree_required: "请先阅读并同意 AGPL 许可协议。",
    installing_title: "正在安装 Cuprum",
    installing_note: "安装完成前请不要关闭此窗口。",
    stages: [
        "准备安装目录…",
        "复制程序文件…",
        "复制资源文件…",
        "写入快捷方式和注册表…",
        "收尾…",
    ],
    done_title: "安装完成",
    done_fmt: "Cuprum {version} 已安装到\n{dir}",
    failed_title: "安装失败",
    failed_fmt: "安装程序返回错误（代码 {code}）。请关闭 Cuprum 后重试。",
    failed_os: "Cuprum 需要 Windows 10 1809（build 17763）或更高版本。",
    failed_no_code: "无法启动安装程序。请关闭 Cuprum 后重试。",
    blocked_title: "请先卸载旧版",
    blocked_body: "检测到旧版 Inno Setup 安装的 Cuprum。请先在系统设置中卸载旧版，再运行此安装器。",
    missing_title: "安装包不完整",
    missing_body: "内嵌的安装核心缺失，请重新下载安装包。",
    browse_title: "选择 Cuprum 安装目录",
    dir_empty: "请填写安装位置。",
    dir_quotes: "安装位置不能包含引号。",
    dir_invalid: "请输入完整的 Windows 路径，例如 C:\\Users\\you\\AppData\\Local\\Programs\\Cuprum。",
};

static JA: Strings = Strings {
    install_title: "Cuprum をインストール",
    install_sub: "インストール先とショートカットの設定を選びます。",
    install_dir: "インストール先",
    browse: "参照…",
    desktop: "デスクトップにショートカットを作成",
    note: "現在のユーザーにのみインストールします。管理者権限は不要です。\nWindows 10 バージョン 1809 以降が必要です。",
    steps: ["設定", "インストール", "完了"],
    install_button: "インストール",
    cancel_button: "キャンセル",
    close_button: "閉じる",
    launch_button: "Cuprum を起動",
    license_button: "AGPL",
    license_title: "ライセンス · AGPL-3.0-or-later",
    back_button: "戻る",
    agree_label: "AGPL-3.0-or-later ライセンスを読み、同意します。",
    agree_required: "インストールする前に AGPL ライセンスに同意してください。",
    installing_title: "Cuprum をインストール中",
    installing_note: "インストールが完了するまでこのウィンドウを閉じないでください。",
    stages: [
        "インストール先を準備中…",
        "プログラムファイルをコピー中…",
        "リソースをコピー中…",
        "ショートカットとレジストリを書き込み中…",
        "終了処理中…",
    ],
    done_title: "インストール完了",
    done_fmt: "Cuprum {version} をインストールしました\n{dir}",
    failed_title: "インストールに失敗しました",
    failed_fmt: "インストーラーがエラーコード {code} で終了しました。Cuprum を閉じてから再試行してください。",
    failed_os: "Cuprum には Windows 10 バージョン 1809 (build 17763) 以降が必要です。",
    failed_no_code: "インストーラーを起動できませんでした。Cuprum を閉じてから再試行してください。",
    blocked_title: "先に旧バージョンをアンインストールしてください",
    blocked_body: "Inno Setup 版の旧 Cuprum が見つかりました。設定の「アプリ」から旧バージョンをアンインストールしてから、もう一度実行してください。",
    missing_title: "インストーラーの本体がありません",
    missing_body: "内蔵されたインストールコアが見つかりません。セットアップパッケージをダウンロードし直してください。",
    browse_title: "Cuprum のインストール先を選択",
    dir_empty: "インストール先を入力してください。",
    dir_quotes: "インストール先に引用符は使用できません。",
    dir_invalid: "C:\\Users\\you\\AppData\\Local\\Programs\\Cuprum のような完全な Windows パスを入力してください。",
};

pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &EN,
        Lang::Zh => &ZH,
        Lang::Ja => &JA,
    }
}

pub const MARK: [&str; 12] = [
    "....GGGG....",
    "..GGCCGGGG..",
    ".GCCCCGCCGG.",
    ".GCCCCCCCCG.",
    "..GCCCCCC...",
    "..GGCCCCC...",
    "...GGCCC....",
    "....GGG.....",
    ".....G......",
    "............",
    "............",
    "............",
];
