use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

const EN_JSON: &str = include_str!("../../../../Locales/en.json");
const LANG_ZH_CN: u8 = 0;
const LANG_EN_US: u8 = 1;

static LANGUAGE: AtomicU8 = AtomicU8::new(LANG_ZH_CN);
static ENGLISH_MAP: OnceLock<HashMap<String, String>> = OnceLock::new();

fn english_map() -> &'static HashMap<String, String> {
    ENGLISH_MAP.get_or_init(|| {
        let trimmed = EN_JSON.strip_prefix('\u{FEFF}').unwrap_or(EN_JSON);
        let mut map: HashMap<String, String> = serde_json::from_str(trimmed).unwrap_or_default();
        for (zh, en) in EXTRA_EN_STRINGS {
            map.entry((*zh).to_string())
                .or_insert_with(|| (*en).to_string());
        }
        map
    })
}

const EXTRA_EN_STRINGS: &[(&str, &str)] = &[
    ("显示桌面悬浮按钮", "Show floating desktop button"),
    ("开机自启时最小化", "Start minimized at sign-in"),
    (
        "单击任务栏、托盘或悬浮按钮可打开或收起启动台。拖动悬浮按钮可调整位置。",
        "Click the taskbar icon, tray icon or floating button to show or hide LaunchPad. Drag the floating button to move it.",
    ),
    ("无法显示悬浮按钮", "Could not show the floating button"),
    ("电脑文件", "Local files"),
    ("匹配", "Matches"),
    ("文件夹", "Folder"),
    ("秒", "s"),
    ("修改快捷键", "Change shortcut"),
    ("设置分类快捷键", "Set category shortcut"),
    ("无法清除", "Cannot clear"),
    (
        "全局呼出快捷键不可清除，请设置一个组合键。",
        "The global shortcut cannot be cleared. Please set a key combination.",
    ),
    ("快捷键冲突", "Shortcut conflict"),
    ("快捷键注册失败", "Failed to register shortcut"),
    ("请在设置中更改快捷键。", "Change the shortcut in Settings."),
    (
        "可能与其他软件冲突，已恢复原快捷键。请更换组合键。",
        "It may conflict with another app. Restored the previous shortcut; please choose another.",
    ),
    (
        "快捷键已修改并立即生效。",
        "Shortcut updated and active immediately.",
    ),
    ("修改全局快捷键", "Change global shortcut"),
    (
        "按下该组合键可随时呼出或隐藏启动台。",
        "Press this shortcut anytime to show or hide LaunchPad.",
    ),
    (
        "主题中心将在后续里程碑中提供",
        "Theme center is coming in a later milestone.",
    ),
    ("请按下组合键…", "Press a key combination…"),
    (
        "正在监听按键，请按下组合键（需包含 Ctrl / Alt / Shift / Win 之一），按 Esc 取消。",
        "Listening for keys. Press a combination including Ctrl, Alt, Shift, or Win (Esc to cancel).",
    ),
    (
        "已捕获当前快捷键，可重新按下更换，或点击“确定”保存。",
        "Current shortcut captured. Press a new combination to replace it, or click OK to save.",
    ),
    (
        "请至少包含一个修饰键（Ctrl / Alt / Shift / Win）。",
        "Include at least one modifier key (Ctrl / Alt / Shift / Win).",
    ),
    (
        "已捕获，可重新按下更换，或点击“确定”保存。",
        "Captured. Press another combination to replace it, or click OK to save.",
    ),
    ("清除", "Clear"),
    ("重命名分类", "Rename category"),
    ("分类名称：", "Category name:"),
    ("分类名称重复", "Duplicate category name"),
    (
        "已存在同名分类，请换一个名称。",
        "A category with this name already exists. Please enter a different name.",
    ),
    (
        "即时切换，无过渡动画。",
        "Instant switch with no transition animation.",
    ),
    (
        "该组合键已被主呼出快捷键占用，请换一个。",
        "This shortcut is already used by the main launcher shortcut.",
    ),
    ("拖动排序", "Drag to reorder"),
    (
        "（示例，功能将在后续里程碑完善）",
        "(Preview placeholder; full features coming in a later milestone.)",
    ),
    (
        "备份与恢复功能将在 M9 提供。",
        "Backup & Restore will be available in M9.",
    ),
    (
        "插件功能将在 M6 提供。",
        "Plugin support will be available in M6.",
    ),
    (
        "主题中心将在 M5 提供。",
        "Theme Center will be available in M5.",
    ),
    (
        "软件更新将在 M9 提供。",
        "Software updates will be available in M9.",
    ),
    (
        "页面内容将在 M7 提供。",
        "Category plugin pages will be available in M7.",
    ),
    (
        "为分类“{0}”设置全局快捷键，按下后启动台打开并直接切换到该分类。",
        "Set a global shortcut for \"{0}\". Pressing it opens LaunchPad straight to this category.",
    ),
    (
        "该组合键已被分类“{0}”占用，请换一个。",
        "This shortcut is already used by category \"{0}\". Please choose another.",
    ),
    ("（{0} 个条目）", " ({0} items)"),
    (
        "清空全部 {0} 个条目？（磁盘文件不受影响）",
        "Clear all {0} items? (Files on disk will not be deleted.)",
    ),
    (
        "配置与插件已恢复。",
        "Configuration and plugins have been restored.",
    ),
    ("分类名称不能为空。", "Category name cannot be empty."),
    ("图标底色与透明度…", "Icon background & opacity…"),
    (
        "背景无法加载，已使用主题底色。请重新选择素材或更换视频编码。",
        "Unable to load background media; using theme surface color instead. Choose another file or video codec.",
    ),
    (
        "确定要恢复默认主题吗？\n全局配色、背景、材质、图标外观以及各分类的独立主题配置将全部回归默认。",
        "Reset theme defaults?\nGlobal colors, backgrounds, materials, icon appearance and all category theme overrides will be reset.",
    ),
    ("插件样式（M6）", "Plugin styles (M6)"),
    ("恢复默认设置", "Reset icon appearance"),
    ("恢复默认配置", "Reset shadow"),
    ("确认", "Confirm"),
    ("主界面效果", "Icon shadow preview"),
    (
        "拖动太阳或滑块实时更新",
        "Drag the sun or slider for a live preview",
    ),
    ("选择颜色", "Choose color"),
    ("十六进制", "Hex"),
    ("暂无已保存的主题预设", "No saved theme presets"),
    ("选择保存的主题…", "Select a saved theme…"),
    (
        "· 全局快捷键呼出（默认 Alt + Space）\n· 拖入文件 / 快捷方式即可添加\n· 拖动图标排序，拖到另一个图标上可合并为文件夹\n· 开机自启、浅色 / 深色主题",
        "· Global shortcut to show/hide (default Alt + Space)\n· Drag and drop files or shortcuts to add items\n· Drag icons to reorder, or onto another icon to merge into a folder\n· Auto-start on sign-in, light / dark theme",
    ),
    ("管理插件", "Manage plugins"),
    ("插件操作", "Plugin actions"),
    ("插件快捷操作", "Plugin quick actions"),
    ("暂无可用插件操作", "No plugin actions available"),
    ("禁用插件", "Disable plugin"),
    ("删除插件", "Remove plugin"),
    ("已禁用插件", "Plugin disabled"),
    ("插件已删除", "Plugin removed"),
    (
        "移除插件程序，保留独立设置与数据。",
        "Remove the plugin program; keep its settings and data.",
    ),
    ("启用插件", "Enable plugin"),
    ("插件", "Plugins"),
    ("需要迁移（API v1）", "Needs migration (API v1)"),
    ("查看迁移说明", "Migration guide"),
    ("安装插件", "Install plugin"),
    ("安装插件…", "Install plugin…"),
    ("正在导入…", "Importing…"),
    ("LaunchPad 插件", "LaunchPad plugin"),
    ("插件操作完成", "Plugin action completed"),
    ("插件操作失败", "Plugin action failed"),
    ("插件窗口已打开", "Plugin window is already open"),
    ("插件结果", "Plugin results"),
    (
        "插件功能将在 M6 提供。",
        "Plugin support is available in this version.",
    ),
    (
        "尚未安装插件。导入 .qdtplugin 文件开始使用。",
        "No plugins installed yet. Import a .qdtplugin file to get started.",
    ),
    (
        "插件按需运行。安装后需手动启用，请仅使用可信来源的插件。",
        "Plugins run on demand and must be enabled manually. Only install plugins from trusted sources.",
    ),
    (
        "此插件基于 API v1，需要迁移后才能启用。",
        "This plugin uses API v1. Migrate it before enabling.",
    ),
    ("插件已更新。", "Plugin updated."),
    ("已导入并启用插件。", "Plugin imported and enabled."),
    ("导入并启用插件", "Import and enable plugin"),
    ("更新插件", "Update plugin"),
    ("导入并启用", "Import & enable"),
    ("更新", "Update"),
    (
        "确认后将直接导入并启用插件。",
        "Confirming imports and enables the plugin right away.",
    ),
    (
        "确认后将覆盖安装，保留原有设置、数据和启用状态。",
        "Confirming replaces the installed version and keeps settings, data and enabled state.",
    ),
    ("开发者", "Developer"),
    ("来源", "Source"),
    ("宿主接口权限", "Host permissions"),
    ("写入剪贴板", "write to clipboard"),
    ("打开本地文件或文件夹", "open local files or folders"),
    ("读取选中条目的路径", "read the path of the selected item"),
    (
        "只读访问绑定分类中的文件",
        "read-only access to files in the bound category",
    ),
    (
        "此插件提供本地分类页面，文件访问范围由下方权限决定，不开放网络。",
        "This plugin contributes local category pages. File access is limited to the permissions below; no network access is granted.",
    ),
    (
        "此外观插件仅声明图标样式，不运行后台程序。",
        "This appearance plugin only declares icon styles and runs no background program.",
    ),
    (
        "插件是独立程序，可使用当前用户权限访问电脑；这不是安全沙箱。仅启用你信任的插件。",
        "Plugins are separate programs with your user account's OS access; this is not a security sandbox. Only enable plugins you trust.",
    ),
    ("最近错误", "Last error"),
    ("错误日志", "Error log"),
    ("搜索前缀", "Search prefix"),
    ("已启用", "Enabled"),
    ("已停用", "Disabled"),
    ("启用", "Enable"),
    ("停用", "Disable"),
    ("卸载", "Uninstall"),
    ("保存", "Save"),
    ("已保存", "Saved"),
    ("关闭", "Close"),
    ("快捷操作", "Actions"),
    ("插件设置", "Plugin settings"),
    ("搜索", "Search"),
    ("未设置快捷键", "No shortcut"),
    ("添加快捷键", "Add shortcut"),
    ("修改快捷键", "Change shortcut"),
    ("删除快捷键", "Remove shortcut"),
    (
        "启用插件后快捷键生效。",
        "Enable the plugin to activate this shortcut.",
    ),
    ("暂无支持快捷键的插件。", "No plugins support shortcuts."),
    ("设置插件快捷键", "Set plugin shortcut"),
    (
        "按下组合键后打开插件主界面。",
        "Press the shortcut to open the plugin's main panel.",
    ),
    (
        "该组合键已被主界面或分类占用，请换一个。",
        "This key combination is used by the main window or a category. Choose another.",
    ),
    (
        "该组合键已被插件“{0}”占用，请换一个。",
        "This key combination is used by the plugin \"{0}\". Choose another.",
    ),
    (
        "快捷键已被占用，请修改组合键。",
        "This shortcut is already in use. Choose another combination.",
    ),
    ("新拟态", "Neumorphic"),
    ("声明式", "Declarative"),
    (
        "启用外观插件后，其图标样式会显示在这里。",
        "Enabled appearance plugins contribute icon styles here.",
    ),
    (
        "插件未启用或已卸载，已回退为",
        "Plugin disabled or missing; falling back to",
    ),
    ("效果强度", "Effect strength"),
    ("装饰线宽", "Decoration width"),
    ("动画速度", "Animation speed"),
    ("恢复效果默认值", "Restore effect defaults"),
    (
        "未找到本地迁移说明文档，请查看项目 docs/skills/launchpad-plugin-migration。",
        "Local migration guide was not found. See docs/skills/launchpad-plugin-migration in the project.",
    ),
];

pub fn set_language(lang: &str) {
    let code = if lang == "en-US" {
        LANG_EN_US
    } else {
        LANG_ZH_CN
    };
    LANGUAGE.store(code, Ordering::Relaxed);
}

pub fn language() -> &'static str {
    if LANGUAGE.load(Ordering::Relaxed) == LANG_EN_US {
        "en-US"
    } else {
        "zh-CN"
    }
}

pub fn t(key: &str) -> &str {
    if LANGUAGE.load(Ordering::Relaxed) == LANG_EN_US
        && let Some(text) = english_map().get(key)
    {
        return text.as_str();
    }
    key
}
