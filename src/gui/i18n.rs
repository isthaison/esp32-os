//! Multi-language (English / Vietnamese / Simplified Chinese) localization.

use portable_atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    En = 0,
    Vi = 1,
    Zh = 2,
}

impl Language {
    pub const fn from_id(id: u8) -> Self {
        match id {
            1 => Self::Vi,
            2 => Self::Zh,
            _ => Self::En,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(Language::En as u8);

pub fn lang() -> Language {
    Language::from_id(LANG.load(Ordering::Relaxed))
}

pub fn set_lang(l: Language) {
    LANG.store(l as u8, Ordering::Relaxed);
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Key {
    AppsTitle,
    AppsSub,
    SystemTitle,
    SystemSub,
    TasksTitle,
    TasksSub,
    ControlTitle,
    ControlSub,
    WifiTitle,
    WifiSub,
    BtTitle,
    BtSub,
    ThemeTitle,
    ThemeSub,
    MapsTitle,
    MapsSub,
    AboutTitle,
    AboutSub,
    TileSystem,
    TileTasks,
    TileControl,
    TileWifi,
    TileBt,
    TileTheme,
    TileMaps,
    TileStartCnt,
    TileStopCnt,
    TileAbout,
    Scan,
    Scanning,
    DarkMode,
    LightMode,
    ModeHeader,
    AccentHeader,
    LangHeader,
    LangEn,
    LangVi,
    LangZh,
    Close,
    AllControls,
    Start,
    Exit,
    Navigating,
    StopNavigation,
    Swap,
    Next,
    WifiOn,
    WifiOff,
    BleOn,
    BleOff,
    ClearLog,
    Reboot,
}

pub fn tr(key: Key) -> &'static str {
    match (lang(), key) {
        // Screen headers
        (Language::En, Key::AppsTitle) => "Applications",
        (Language::Vi, Key::AppsTitle) => "Ứng dụng",
        (Language::Zh, Key::AppsTitle) => "应用",

        (Language::En, Key::AppsSub) => "Apps & quick actions",
        (Language::Vi, Key::AppsSub) => "Ứng dụng & tác vụ",
        (Language::Zh, Key::AppsSub) => "应用列表",

        (Language::En, Key::SystemTitle) => "System",
        (Language::Vi, Key::SystemTitle) => "Hệ thống",
        (Language::Zh, Key::SystemTitle) => "系统",

        (Language::En, Key::SystemSub) => "Status & memory",
        (Language::Vi, Key::SystemSub) => "Trạng thái & bộ nhớ",
        (Language::Zh, Key::SystemSub) => "系统状态",

        (Language::En, Key::TasksTitle) => "Tasks",
        (Language::Vi, Key::TasksTitle) => "Tác vụ",
        (Language::Zh, Key::TasksTitle) => "任务",

        (Language::En, Key::TasksSub) => "Scheduler & CPU",
        (Language::Vi, Key::TasksSub) => "Tiến trình đang chạy",
        (Language::Zh, Key::TasksSub) => "运行中",

        (Language::En, Key::ControlTitle) => "Control Center",
        (Language::Vi, Key::ControlTitle) => "Điều khiển",
        (Language::Zh, Key::ControlTitle) => "控制",

        (Language::En, Key::ControlSub) => "Audio, display & power",
        (Language::Vi, Key::ControlSub) => "Âm thanh & độ sáng",
        (Language::Zh, Key::ControlSub) => "音量与亮度",

        (Language::En, Key::WifiTitle) => "Wi-Fi",
        (Language::Vi, Key::WifiTitle) => "Wi-Fi",
        (Language::Zh, Key::WifiTitle) => "无线网络",

        (Language::En, Key::WifiSub) => "WLAN & access points",
        (Language::Vi, Key::WifiSub) => "Quét & kết nối mạng",
        (Language::Zh, Key::WifiSub) => "无线连接",

        (Language::En, Key::BtTitle) => "Bluetooth",
        (Language::Vi, Key::BtTitle) => "Bluetooth",
        (Language::Zh, Key::BtTitle) => "蓝牙",

        (Language::En, Key::BtSub) => "BLE & devices",
        (Language::Vi, Key::BtSub) => "Quét thiết bị BLE",
        (Language::Zh, Key::BtSub) => "蓝牙设备",

        (Language::En, Key::ThemeTitle) => "Theme & Lang",
        (Language::Vi, Key::ThemeTitle) => "Giao diện & Ngôn ngữ",
        (Language::Zh, Key::ThemeTitle) => "主题与语言",

        (Language::En, Key::ThemeSub) => "Mode, accent & language",
        (Language::Vi, Key::ThemeSub) => "Sáng/tối, màu & ngôn ngữ",
        (Language::Zh, Key::ThemeSub) => "模式与语言设置",

        (Language::En, Key::MapsTitle) => "Maps",
        (Language::Vi, Key::MapsTitle) => "Bản đồ",
        (Language::Zh, Key::MapsTitle) => "地图",

        (Language::En, Key::MapsSub) => "Google Maps & routing",
        (Language::Vi, Key::MapsSub) => "Bản đồ & chỉ đường",
        (Language::Zh, Key::MapsSub) => "地图导航",

        (Language::En, Key::AboutTitle) => "About OS",
        (Language::Vi, Key::AboutTitle) => "Giới thiệu",
        (Language::Zh, Key::AboutTitle) => "关于系统",

        (Language::En, Key::AboutSub) => "Build & hardware",
        (Language::Vi, Key::AboutSub) => "Thông tin phần cứng",
        (Language::Zh, Key::AboutSub) => "硬件信息",

        // Launcher tiles
        (Language::En, Key::TileSystem) => "SYSTEM",
        (Language::Vi, Key::TileSystem) => "HỆ THỐNG",
        (Language::Zh, Key::TileSystem) => "系统",

        (Language::En, Key::TileTasks) => "TASKS",
        (Language::Vi, Key::TileTasks) => "TÁC VỤ",
        (Language::Zh, Key::TileTasks) => "任务",

        (Language::En, Key::TileControl) => "CONTROL",
        (Language::Vi, Key::TileControl) => "ĐIỀU KHIỂN",
        (Language::Zh, Key::TileControl) => "控制",

        (Language::En, Key::TileWifi) => "WI-FI",
        (Language::Vi, Key::TileWifi) => "WI-FI",
        (Language::Zh, Key::TileWifi) => "无线",

        (Language::En, Key::TileBt) => "BLUETOOTH",
        (Language::Vi, Key::TileBt) => "BLUETOOTH",
        (Language::Zh, Key::TileBt) => "蓝牙",

        (Language::En, Key::TileTheme) => "THEME",
        (Language::Vi, Key::TileTheme) => "GIAO DIỆN",
        (Language::Zh, Key::TileTheme) => "主题",

        (Language::En, Key::TileMaps) => "MAPS",
        (Language::Vi, Key::TileMaps) => "BẢN ĐỒ",
        (Language::Zh, Key::TileMaps) => "地图",

        (Language::En, Key::TileStartCnt) => "START CNT",
        (Language::Vi, Key::TileStartCnt) => "MỞ ĐẾM",
        (Language::Zh, Key::TileStartCnt) => "开启任务",

        (Language::En, Key::TileStopCnt) => "STOP CNT",
        (Language::Vi, Key::TileStopCnt) => "DỪNG ĐẾM",
        (Language::Zh, Key::TileStopCnt) => "关闭任务",

        (Language::En, Key::TileAbout) => "ABOUT OS",
        (Language::Vi, Key::TileAbout) => "GIỚI THIỆU",
        (Language::Zh, Key::TileAbout) => "关于",

        // Common actions & labels
        (Language::En, Key::Scan) => "SCAN",
        (Language::Vi, Key::Scan) => "QUÉT",
        (Language::Zh, Key::Scan) => "扫描",

        (Language::En, Key::Scanning) => "SCAN...",
        (Language::Vi, Key::Scanning) => "ĐANG QUÉT",
        (Language::Zh, Key::Scanning) => "扫描中",

        (Language::En, Key::DarkMode) => "DARK",
        (Language::Vi, Key::DarkMode) => "TỐI",
        (Language::Zh, Key::DarkMode) => "深色",

        (Language::En, Key::LightMode) => "LIGHT",
        (Language::Vi, Key::LightMode) => "SÁNG",
        (Language::Zh, Key::LightMode) => "浅色",

        (Language::En, Key::ModeHeader) => "APPEARANCE",
        (Language::Vi, Key::ModeHeader) => "CHẾ ĐỘ SÁNG/TỐI",
        (Language::Zh, Key::ModeHeader) => "外观模式",

        (Language::En, Key::AccentHeader) => "ACCENT COLOR",
        (Language::Vi, Key::AccentHeader) => "MÀU NHẤN",
        (Language::Zh, Key::AccentHeader) => "强调色",

        (Language::En, Key::LangHeader) => "LANGUAGE",
        (Language::Vi, Key::LangHeader) => "NGÔN NGỮ",
        (Language::Zh, Key::LangHeader) => "语言",

        (_, Key::LangEn) => "ENGLISH",
        (_, Key::LangVi) => "TIẾNG VIỆT",
        (_, Key::LangZh) => "中文",

        (Language::En, Key::Close) => "CLOSE",
        (Language::Vi, Key::Close) => "ĐÓNG",
        (Language::Zh, Key::Close) => "关闭",

        (Language::En, Key::AllControls) => "ALL CONTROLS",
        (Language::Vi, Key::AllControls) => "TẤT CẢ",
        (Language::Zh, Key::AllControls) => "控制设置",

        (Language::En, Key::Start) => "START",
        (Language::Vi, Key::Start) => "BẮT ĐẦU",
        (Language::Zh, Key::Start) => "开始",

        (Language::En, Key::Exit) => "EXIT",
        (Language::Vi, Key::Exit) => "THOÁT",
        (Language::Zh, Key::Exit) => "退出",

        (Language::En, Key::Navigating) => "NAVIGATING",
        (Language::Vi, Key::Navigating) => "ĐANG DẪN ĐƯỜNG",
        (Language::Zh, Key::Navigating) => "导航中",

        (Language::En, Key::StopNavigation) => "STOP",
        (Language::Vi, Key::StopNavigation) => "DỪNG",
        (Language::Zh, Key::StopNavigation) => "结束导航",

        (Language::En, Key::Swap) => "SWAP",
        (Language::Vi, Key::Swap) => "ĐỔI A/B",
        (Language::Zh, Key::Swap) => "交换",

        (Language::En, Key::Next) => "NEXT",
        (Language::Vi, Key::Next) => "TIẾP",
        (Language::Zh, Key::Next) => "下一步",

        (Language::En, Key::WifiOn) => "WI-FI: ON",
        (Language::Vi, Key::WifiOn) => "WI-FI: BẬT",
        (Language::Zh, Key::WifiOn) => "无线: 开",

        (Language::En, Key::WifiOff) => "WI-FI: OFF",
        (Language::Vi, Key::WifiOff) => "WI-FI: TẮT",
        (Language::Zh, Key::WifiOff) => "无线: 关",

        (Language::En, Key::BleOn) => "BLE: ON",
        (Language::Vi, Key::BleOn) => "BLE: BẬT",
        (Language::Zh, Key::BleOn) => "蓝牙: 开",

        (Language::En, Key::BleOff) => "BLE: OFF",
        (Language::Vi, Key::BleOff) => "BLE: TẮT",
        (Language::Zh, Key::BleOff) => "蓝牙: 关",

        (Language::En, Key::ClearLog) => "CLEAR LOG",
        (Language::Vi, Key::ClearLog) => "XÓA LOG",
        (Language::Zh, Key::ClearLog) => "清除日志",

        (Language::En, Key::Reboot) => "REBOOT",
        (Language::Vi, Key::Reboot) => "KHỞI ĐỘNG",
        (Language::Zh, Key::Reboot) => "重启",
    }
}
