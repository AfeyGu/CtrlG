//! 适配规则：引擎 + 规则（格式见 docs/adapters.md）。
//!
//! 规则来源：内置规则（编译进程序）+ 用户规则（%LOCALAPPDATA%/CtrlG/rules 下的 json），
//! 同 id 时用户覆盖内置；每次查询都重新扫描目录，改文件后无需重启。

use serde::Deserialize;
use std::collections::HashMap;

use windows::Win32::Foundation::HWND;

/// 一份规则文件里的单条规则。
#[derive(Debug, Deserialize, Clone)]
pub struct Rule {
    pub schema: u32,
    pub id: String,
    /// 引擎方言：`win32`（默认，靠 HWND 消息）或 `uia`（Qt 自绘，靠 UIA 元素）
    #[serde(default)]
    pub dialect: Option<String>,
    #[serde(rename = "match")]
    pub matcher: Matcher,
    #[serde(default)]
    pub targets: HashMap<String, TargetSpec>,
    /// 跳转步骤：字符串=内置具名步骤（win32 方言用），对象=通用动作（uia 方言用）
    #[serde(default)]
    pub steps: Vec<Step>,
    /// UIA 方言的「读当前路径」说明：读哪个元素、要不要先点开、读完按什么键收起
    #[serde(default)]
    pub reader: Option<ReadSpec>,
}

/// 一步动作：要么是具名步骤（`"writeTargetPath"`），要么是通用动作对象（`{"op":"setValue",...}`）。
#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub enum Step {
    Name(String),
    Op(Op),
}

/// 通用动作：引擎只认这些 op，具体点哪个窗口、哪个控件由规则文件指定。
#[derive(Debug, Deserialize, Clone)]
pub struct Op {
    pub op: String,
    #[serde(default)]
    pub element: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub ms: Option<u64>,
    #[serde(default)]
    pub timeout: Option<u64>,
    #[serde(default)]
    pub interval: Option<u64>,
    /// 列表类控件：按子元素顺序点击
    #[serde(default)]
    pub list: Option<String>,
    /// 跳过前 N 个可点条目
    #[serde(default)]
    pub skip: Option<usize>,
    #[serde(rename = "minHeight", default)]
    pub min_height: Option<i32>,
    #[serde(rename = "untilExists", default)]
    pub until_exists: Option<String>,
    /// 只有该元素不存在时才执行本步（条件执行）
    #[serde(rename = "whenMissing", default)]
    pub when_missing: Option<String>,
    #[serde(default)]
    pub check: Option<Check>,
}

/// 等待/校验的条件。
#[derive(Debug, Deserialize, Clone)]
pub struct Check {
    #[serde(default)]
    pub exists: Option<String>,
    #[serde(default)]
    pub missing: Option<String>,
    #[serde(rename = "readPath", default)]
    pub read_path: Option<ReadSpec>,
    /// 与读出值比较（支持 `{target}` 占位符）
    #[serde(default)]
    pub equals: Option<String>,
}

/// 「读一个路径」的通用说明：可选的前置条件、点开方式、读哪个元素、读完按什么键。
#[derive(Debug, Deserialize, Clone)]
pub struct ReadSpec {
    #[serde(default)]
    pub requires: Option<String>,
    #[serde(default)]
    pub reveal: Option<Reveal>,
    pub read: String,
    #[serde(rename = "closeKey", default)]
    pub close_key: Option<String>,
    /// 收起编辑态后等待多久，默认 150ms
    #[serde(rename = "waitAfterClose", default)]
    pub wait_after_close: Option<u64>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct Reveal {
    /// 点该元素最后一个子元素的右侧（面包屑展开为输入框）
    #[serde(rename = "clickRight", default)]
    pub click_right: Option<String>,
    /// 点击点相对「最后一个子元素右边缘」的水平偏移，默认 12px
    #[serde(rename = "offsetX", default)]
    pub offset_x: Option<i32>,
    /// 点击后等待多久再读，默认 400ms
    #[serde(rename = "waitAfter", default)]
    pub wait_after: Option<u64>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct Matcher {
    #[serde(default)]
    pub process: Option<OneOrMany<String>>,
    #[serde(rename = "windowClass", default)]
    pub window_class: Option<String>,
    /// 窗口标题（自绘对话框常用它区分「另存为/打开」和主窗口）
    #[serde(default)]
    pub title: Option<OneOrMany<String>>,
    #[serde(default)]
    pub requires: Vec<Atom>,
}

/// 原子条件 / 定位器共用的形状：类名、控件 id、可见性，可带父链。
#[derive(Debug, Deserialize, Clone)]
pub struct Atom {
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub id: Option<OneOrMany<i32>>,
    #[serde(default)]
    pub visible: Option<bool>,
    #[serde(default)]
    pub parent: Option<Box<Atom>>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub enum OneOrMany<T> {
    One(T),
    Many(Vec<T>),
}

impl<T: Clone> OneOrMany<T> {
    pub fn values(&self) -> Vec<T> {
        match self {
            OneOrMany::One(v) => vec![v.clone()],
            OneOrMany::Many(v) => v.clone(),
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub enum TargetSpec {
    One(Locator),
    Many(Vec<Locator>),
}

impl TargetSpec {
    pub fn locators(&self) -> Vec<&Locator> {
        match self {
            TargetSpec::One(l) => vec![l],
            TargetSpec::Many(ls) => ls.iter().collect(),
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
pub struct Locator {
    pub kind: String,
    #[serde(flatten)]
    pub atom: Atom,
    /// true 表示取全部命中（如地址栏候选），默认只取第一个。
    #[serde(default)]
    pub all: bool,
}

/// 一次控件树快照中的一个子窗口，供匹配与定位共用（与 dialog::CtrlInfo 同形）。
#[derive(Debug, Clone)]
pub struct Ctrl {
    pub hwnd: HWND,
    pub parent: HWND,
    pub class: String,
    pub id: i32,
    pub visible: bool,
}

/// 内置规则：与用户规则同格式，直接编译进来。
const BUILTIN: &[&str] = &[
    include_str!("../assets/rules/modern-open-save.json"),
    include_str!("../assets/rules/autocad-classic.json"),
    include_str!("../assets/rules/wps-save-as.json"),
];

/// 规则目录，按优先级从高到低：
/// 1. exe 同目录的 rules 子目录（便携部署，跟着程序走）
/// 2. `%LOCALAPPDATA%/CtrlG/rules`（安装到 Program Files 时 exe 目录不可写，退回这里）
pub fn rule_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.join("rules"));
        }
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        dirs.push(std::path::PathBuf::from(base).join("CtrlG").join("rules"));
    }
    dirs
}

/// 兼容旧接口：返回第一个（最高优先级）规则目录。
pub fn user_rules_dir() -> Option<std::path::PathBuf> {
    rule_dirs().into_iter().next()
}

/// 首次运行把内置规则写成文件，供用户参考/修改；已存在的文件不覆盖。
pub fn seed_user_rules() {
    // 优先释放到 exe 同目录（便携）；不可写（如安装在 Program Files）则退回 LOCALAPPDATA
    let Some(dir) = rule_dirs().into_iter().find(|dir| std::fs::create_dir_all(dir).is_ok())
    else {
        return;
    };
    let files = [
        ("modern-open-save.json", BUILTIN[0]),
        ("autocad-classic.json", BUILTIN[1]),
        ("wps-save-as.json", BUILTIN[2]),
    ];
    let mut written = 0;
    for (name, text) in files {
        let path = dir.join(name);
        if !path.exists() && std::fs::write(&path, text).is_ok() {
            written += 1;
        }
    }
    if written > 0 {
        crate::log::log("规则", &format!("已释放 {written} 份内置规则到 {}", dir.display()));
    }
    let builtin = builtin_rules().len();
    let user = user_rules().len();
    crate::log::log(
        "规则",
        &format!("生效规则 {builtin}+{user} 条（内置+用户，同 id 用户覆盖）；目录 {}", dir.display()),
    );
}

/// 用户规则：逐文件解析，坏文件只记日志。
pub fn user_rules() -> Vec<Rule> {
    let mut out = Vec::new();
    // 顺序读所有目录，后面的（低优先级）先入，再由前面的覆盖，保证 exe 同目录优先
    for dir in rule_dirs().into_iter().rev() {
        out.extend(read_rules_in(&dir));
    }
    out.sort_by_key(|rule| rule.id.clone());
    out.dedup_by_key(|rule| rule.id.clone());
    out
}

fn read_rules_in(dir: &std::path::Path) -> Vec<Rule> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        match serde_json::from_str::<Rule>(&text) {
            Ok(rule) => out.push(rule),
            Err(err) => crate::log::log(
                "规则",
                &format!("用户规则解析失败 {}：{err}", path.display()),
            ),
        }
    }
    out
}

/// 生效规则集：内置规则被同 id 的用户规则覆盖。
pub fn effective_rules() -> Vec<Rule> {
    let user = user_rules();
    if user.is_empty() {
        return builtin_rules();
    }
    let overridden: Vec<&str> = user.iter().map(|rule| rule.id.as_str()).collect();
    let mut rules: Vec<Rule> = builtin_rules()
        .into_iter()
        .filter(|rule| !overridden.contains(&rule.id.as_str()))
        .collect();
    rules.extend(user);
    rules
}

pub fn builtin_rules() -> Vec<Rule> {
    static CACHE: std::sync::OnceLock<Vec<Rule>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            BUILTIN
                .iter()
                .filter_map(|text| match serde_json::from_str::<Rule>(text) {
                    Ok(rule) => Some(rule),
                    Err(err) => {
                        crate::log::log("规则", &format!("内置规则解析失败：{err}"));
                        None
                    }
                })
                .collect()
        })
        .clone()
}

/// 规则是否适用于该窗口：窗口类必须相等（写了才比较；进程匹配后续接入）。
pub fn matches(rule: &Rule, class: &str, ctrls: &[Ctrl]) -> bool {
    matches_with_title(rule, class, ctrls, "")
}

/// 带窗口标题的匹配（标题为空时忽略 title 条件，供单测与无标题场景使用）。
pub fn matches_with_title(rule: &Rule, class: &str, ctrls: &[Ctrl], title: &str) -> bool {
    if let Some(want) = &rule.matcher.window_class {
        if want != class {
            return false;
        }
    }
    if let Some(titles) = &rule.matcher.title {
        if !titles.values().iter().any(|want| want == title) {
            return false;
        }
    }
    rule.matcher.requires.iter().all(|atom| !find_all(ctrls, atom).is_empty())
}

/// 在候选规则里取「条件最多」的一条；并列视为歧义，不接管（docs/adapters.md §1）。
pub fn most_specific(rules: Vec<Rule>, class: &str, ctrls: &[Ctrl]) -> Option<Rule> {
    let mut hits: Vec<Rule> = rules.into_iter().filter(|rule| matches(rule, class, ctrls)).collect();
    let max = hits.iter().map(|rule| rule.matcher.requires.len()).max()?;
    hits.retain(|rule| rule.matcher.requires.len() == max);
    if hits.len() > 1 {
        crate::log::log("规则", &format!("{} 条同等具体的规则命中，不接管：{}", hits.len(), hits.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join("/")));
        return None;
    }
    hits.pop()
}

/// 当前对话框架匹配到的那条内置规则。
pub unsafe fn matched(dialog: HWND) -> Option<Rule> {
    let ctrls = crate::dialog::ctrl_snapshot(dialog);
    let class = crate::dialog::class_of(dialog);
    let title = crate::dialog::title_of(dialog);
    most_specific_titled(effective_rules(), &class, &ctrls, &title)
}

/// 与 `most_specific` 相同，但把窗口标题一并参与匹配。
pub fn most_specific_titled(rules: Vec<Rule>, class: &str, ctrls: &[Ctrl], title: &str) -> Option<Rule> {
    let mut hits: Vec<Rule> = rules
        .into_iter()
        .filter(|rule| matches_with_title(rule, class, ctrls, title))
        .collect();
    let max = hits.iter().map(|rule| rule.matcher.requires.len()).max()?;
    hits.retain(|rule| rule.matcher.requires.len() == max);
    if hits.len() > 1 {
        crate::log::log("规则", &format!("{} 条同等具体的规则命中，不接管：{}", hits.len(), hits.iter().map(|r| r.id.as_str()).collect::<Vec<_>>().join("/")));
        return None;
    }
    hits.pop()
}

/// 这条规则是不是 UIA 方言（Qt 自绘）。
pub fn is_uia(rule: &Rule) -> bool {
    rule.dialect.as_deref() == Some("uia")
}

/// 定位器解析：返回命中的子窗口（`all` 为 false 时只返回第一个）。
pub fn resolve_target(locator: &Locator, ctrls: &[Ctrl]) -> Vec<HWND> {
    if locator.kind != "win32" {
        return Vec::new();
    }
    let hits = find_all(ctrls, &locator.atom);
    if locator.all {
        hits
    } else {
        hits.into_iter().take(1).collect()
    }
}

fn find_all(ctrls: &[Ctrl], atom: &Atom) -> Vec<HWND> {
    ctrls
        .iter()
        .filter(|c| atom_hit(ctrls, c, atom))
        .map(|c| c.hwnd)
        .collect()
}

fn atom_hit(ctrls: &[Ctrl], ctrl: &Ctrl, atom: &Atom) -> bool {
    if let Some(class) = &atom.class {
        if &ctrl.class != class {
            return false;
        }
    }
    if let Some(ids) = &atom.id {
        if !ids.values().contains(&ctrl.id) {
            return false;
        }
    }
    if let Some(visible) = atom.visible {
        if ctrl.visible != visible {
            return false;
        }
    }
    if let Some(parent) = &atom.parent {
        let Some(p) = ctrls.iter().find(|c| c.hwnd == ctrl.parent) else {
            return false;
        };
        if !atom_hit(ctrls, p, parent) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctrl(hwnd: isize, parent: isize, class: &str, id: i32, visible: bool) -> Ctrl {
        Ctrl { hwnd: HWND(hwnd as *mut _), parent: HWND(parent as *mut _), class: class.into(), id, visible }
    }

    fn tree() -> Vec<Ctrl> {
        vec![
            ctrl(1, 0, "#32770", 0, true),
            ctrl(2, 1, "SHELLDLL_DefView", 0, true),
            ctrl(3, 1, "Button", 1, true),
            ctrl(4, 1, "FloatNotifySink", 0, true),
            ctrl(5, 4, "ComboBox", 0, true),
            ctrl(6, 5, "Edit", 1001, true),
            ctrl(7, 1, "ToolbarWindow32", 1001, true),
        ]
    }

    #[test]
    fn builtin_rule_parses_and_matches_modern_dialog() {
        let rules = builtin_rules();
        assert_eq!(rules.len(), 3);
        let rule = rules.iter().find(|r| r.id == "modern-open-save").unwrap();
        assert_eq!(rule.id, "modern-open-save");
        assert!(matches(rule, "#32770", &tree()));
        assert!(!matches(rule, "#32770", &tree()[..2]));
        assert!(!matches(rule, "Notepad", &tree()));
    }

    #[test]
    fn wps_rule_matches_by_class_and_title_only() {
        let rules = builtin_rules();
        let rule = rules.iter().find(|r| r.id == "wps-save-as").expect("wps rule");
        assert!(is_uia(rule));
        assert!(matches_with_title(rule, "Qt5QWindowIcon", &[], "另存为"));
        assert!(matches_with_title(rule, "Qt5QWindowIcon", &[], "打开"));
        assert!(!matches_with_title(rule, "Qt5QWindowIcon", &[], "WPS Office"));
        assert!(!matches_with_title(rule, "Notepad", &[], "另存为"));
        assert_eq!(rule.steps.len(), 4);
        assert!(matches!(rule.steps[0], Step::Op(ref op) if op.op == "clickList"));
        let reader = rule.reader.as_ref().expect("reader");
        assert_eq!(reader.read, "breadcrumbEditor");
        assert_eq!(rule.targets["filenameEdit"].locators()[0].atom.class.as_deref(), Some("kd::KDTextField"));
    }

    #[test]
    fn autocad_style_rule_matches_only_its_own_signature() {
        let rules = builtin_rules();
        let rule = rules.iter().find(|r| r.id == "autocad-classic").unwrap();
        let mut ctrls = tree();
        ctrls.push(ctrl(8, 1, "ComboBox", 13006, true));
        ctrls.push(ctrl(9, 8, "Edit", 1001, true));
        ctrls.push(ctrl(10, 1, "ComboBox", 13001, true));
        assert!(matches(rule, "#32770", &ctrls));
        assert!(!matches(rule, "#32770", &tree()));
        let edit = resolve_target(rule.targets["filenameEdit"].locators()[0], &ctrls);
        assert_eq!(edit, vec![HWND(9 as *mut _)]);
        let crumb = resolve_target(rule.targets["breadcrumb"].locators()[0], &ctrls);
        assert_eq!(crumb, vec![HWND(10 as *mut _)]);
    }

    #[test]
    fn locator_resolves_by_id_and_parent_chain() {
        let rules = builtin_rules();
        let spec = &rules.iter().find(|r| r.id == "modern-open-save").unwrap().targets["filenameEdit"];
        let ctrls = tree();
        let hits: Vec<isize> = spec
            .locators()
            .iter()
            .flat_map(|loc| resolve_target(loc, &ctrls))
            .map(|h| h.0 as isize)
            .collect();
        assert_eq!(hits, vec![6]);
    }

    #[test]
    fn address_bar_locator_returns_all_candidates() {
        let rules = builtin_rules();
        let spec = &rules.iter().find(|r| r.id == "modern-open-save").unwrap().targets["addressBar"];
        let ctrls = tree();
        let hits: Vec<isize> = spec
            .locators()
            .iter()
            .flat_map(|loc| resolve_target(loc, &ctrls))
            .map(|h| h.0 as isize)
            .collect();
        assert_eq!(hits, vec![7]);
    }
}

/// 按规则步骤执行一次跳转。返回 `None` 表示该规则没有定义步骤（调用方走旧路径）。
pub unsafe fn run(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    dialog: HWND,
    c: &crate::dialog::DlgControls,
    rule: &Rule,
    target: &str,
) -> Option<crate::dialog::JumpOutcome> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Threading::Sleep;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetDlgCtrlID, GetDlgItem, GetParent, IsWindow, SetForegroundWindow,
    };

    use crate::dialog::{self, JumpOutcome};

    if rule.steps.is_empty() {
        return None;
    }
    if is_uia(rule) {
        return Some(run_uia(uia, dialog, rule, target));
    }
    const WM_COMMAND: u32 = 0x0111;
    const CBN_EDITCHANGE: usize = 5;
    let mut folder = target.to_string();
    if !folder.ends_with('\\') {
        folder.push('\\');
    }
    let target_norm = dialog::norm(target);
    let mut original: Option<String> = None;

    for step in &rule.steps {
        let Step::Name(name) = step else {
            crate::log::log("规则", "win32 方言不支持对象动作，跳过");
            continue;
        };
        match name.as_str() {
            "writeTargetPath" => {
                let Some(text) = dialog::get_text(c.edit) else {
                    return Some(JumpOutcome::SendFail("读原文件名失败".into()));
                };
                original = Some(text);
                if !dialog::set_text(c.edit, &folder) {
                    return Some(JumpOutcome::SendFail("写入文件名框失败(权限?)".into()));
                }
            }
            "notifyEditChange" => {
                if let Some(combo) = c.combo {
                    let id = GetDlgCtrlID(combo);
                    let gp = GetParent(combo).unwrap_or_default();
                    let wp = WPARAM(((id as usize) & 0xFFFF) | (CBN_EDITCHANGE << 16));
                    if dialog::send(gp, WM_COMMAND, wp, LPARAM(combo.0 as isize)).is_none() {
                        return Some(JumpOutcome::SendFail("CBN_EDITCHANGE 发送失败".into()));
                    }
                }
            }
            "triggerSubmit" => {
                let ok = if c.ok.0 as isize == 0 {
                    GetDlgItem(Some(dialog), dialog::IDOK).unwrap_or_default()
                } else {
                    c.ok
                };
                let wp = WPARAM((dialog::IDOK as usize) & 0xFFFF);
                if dialog::send(dialog, WM_COMMAND, wp, LPARAM(ok.0 as isize)).is_none() {
                    return Some(JumpOutcome::SendFail("IDOK 发送失败".into()));
                }
            }
            "awaitNavigation" => {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2000);
                let mut navigated = false;
                while std::time::Instant::now() < deadline {
                    if !IsWindow(Some(dialog)).as_bool() {
                        break;
                    }
                    if let Some(cur) = dialog::read_current_dir(uia, &c.toolbars, c.breadcrumb) {
                        if dialog::norm(&cur) == target_norm {
                            navigated = true;
                            break;
                        }
                    }
                    // 打开型对话框导航会重建控件树，缓存句柄失效：每轮重新解析一次
                    if let Some(fc) = dialog::fresh_controls(dialog) {
                        if let Some(cur) = dialog::read_current_dir(uia, &fc.toolbars, fc.breadcrumb) {
                            if dialog::norm(&cur) == target_norm {
                                navigated = true;
                                break;
                            }
                        }
                    }
                    crate::pump();
                    Sleep(30);
                }
                if !navigated {
                    return Some(if IsWindow(Some(dialog)).as_bool() {
                        JumpOutcome::NotConsumed
                    } else {
                        JumpOutcome::DialogGone
                    });
                }
            }
            "restoreFilename" => {
                if let Some(text) = original.clone() {
                    if IsWindow(Some(dialog)).as_bool() {
                        Sleep(200);
                        let edit = if IsWindow(Some(c.edit)).as_bool() {
                            c.edit
                        } else {
                            dialog::fresh_controls(dialog).map(|fc| fc.edit).unwrap_or(c.edit)
                        };
                        if !dialog::set_text(edit, &text) {
                            return Some(JumpOutcome::SendFail("恢复原文件名失败".into()));
                        }
                    }
                }
            }
            other => crate::log::log("规则", &format!("未知步骤 {other}，跳过")),
        }
    }
    let _ = SetForegroundWindow(dialog);
    Some(JumpOutcome::Success)
}

#[cfg(test)]
mod user_rule_tests {
    use super::*;

    #[test]
    fn user_rules_override_builtin_by_id_and_add_new_ones() {
        let root = std::env::temp_dir().join(format!("ctrlg-rules-{}", std::process::id()));
        let dir = root.join("CtrlG").join("rules");
        std::fs::create_dir_all(&dir).expect("mkdir");
        let override_rule = r##"{"schema":1,"id":"modern-open-save","match":{"windowClass":"#32770","requires":[{"class":"X"}]},"steps":["restoreFilename"]}"##;
        let extra_rule = r##"{"schema":1,"id":"custom-rule","match":{"windowClass":"Foo","requires":[{"class":"Y"}]}}"##;
        std::fs::write(dir.join("modern-open-save.json"), override_rule).expect("write");
        std::fs::write(dir.join("custom.json"), extra_rule).expect("write");
        std::fs::write(dir.join("broken.json"), "{ not json").expect("write");

        let previous = std::env::var("LOCALAPPDATA").ok();
        std::env::set_var("LOCALAPPDATA", &root);

        let rules = effective_rules();
        let ids: Vec<&str> = rules.iter().map(|r| r.id.as_str()).collect();
        assert!(ids.contains(&"custom-rule"), "新规则应生效: {ids:?}");
        assert!(ids.contains(&"modern-open-save"));
        let modern = rules.iter().find(|r| r.id == "modern-open-save").unwrap();
        assert_eq!(modern.steps.len(), 1, "用户规则应覆盖内置");
        assert!(ids.contains(&"autocad-classic"), "未被覆盖的内置规则保留");

        match previous {
            Some(value) => std::env::set_var("LOCALAPPDATA", value),
            None => std::env::remove_var("LOCALAPPDATA"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// UIA 方言：逐条执行规则里的通用动作。引擎不知道 WPS、也不知道类名，
/// 一切「读哪个、点哪个、按什么键」都来自规则文件。
unsafe fn run_uia(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    dialog: HWND,
    rule: &Rule,
    target: &str,
) -> crate::dialog::JumpOutcome {
    use crate::dialog::JumpOutcome;

    let mut folder = target.to_string();
    if !folder.ends_with('\\') {
        folder.push('\\');
    }
    let mut ctx = Ctx {
        uia,
        dialog,
        rule,
        target: target.to_string(),
        folder,
        captured: None,
    };
    for step in &rule.steps {
        let op = match step {
            Step::Op(op) => op.clone(),
            Step::Name(name) => {
                crate::log::log("规则", &format!("uia 方言不认识具名步骤 {name}，跳过"));
                continue;
            }
        };
        if let Err(outcome) = exec(&mut ctx, &op) {
            return outcome;
        }
    }
    JumpOutcome::Success
}

struct Ctx<'a> {
    uia: &'a windows::Win32::UI::Accessibility::IUIAutomation,
    dialog: HWND,
    rule: &'a Rule,
    target: String,
    folder: String,
    captured: Option<String>,
}

/// 展开 `{target}` / `{targetFolder}` 占位符。
fn expand(value: &str, ctx: &Ctx) -> String {
    value
        .replace("{target}", &ctx.target)
        .replace("{targetFolder}", &ctx.folder)
}

unsafe fn exec(ctx: &mut Ctx, op: &Op) -> Result<(), crate::dialog::JumpOutcome> {
    use crate::dialog::JumpOutcome;
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;

    match op.op.as_str() {
        "setValue" => {
            let Some(name) = op.element.as_deref() else {
                return Err(JumpOutcome::SendFail("setValue 缺少 element".into()));
            };
            let Some(element) = uia_element(ctx.rule, name, ctx.uia, ctx.dialog) else {
                return Err(JumpOutcome::SendFail(format!("控件 {name} 未找到")));
            };
            let text = expand(op.value.as_deref().unwrap_or(""), ctx);
            if !crate::uia::set_value(&element, &text) {
                return Err(JumpOutcome::SendFail(format!("控件 {name} 写入失败")));
            }
            Ok(())
        }
        "press" => {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(ctx.dialog);
            let vk = match op.key.as_deref().unwrap_or("return") {
                "return" => 0x0D,
                "esc" => 0x1B,
                "tab" => 0x09,
                other => {
                    crate::log::log("规则", &format!("未知按键 {other}"));
                    0x0D
                }
            };
            crate::uia::key(vk);
            std::thread::sleep(std::time::Duration::from_millis(op.ms.unwrap_or(600)));
            Ok(())
        }
        "sleep" => {
            std::thread::sleep(std::time::Duration::from_millis(op.ms.unwrap_or(300)));
            Ok(())
        }
        "capture" => {
            let Some(spec) = op.check.as_ref().and_then(|c| c.read_path.clone()) else {
                return Err(JumpOutcome::SendFail("capture 缺少 check.readPath".into()));
            };
            ctx.captured = read_path(ctx, &spec);
            Ok(())
        }
        "waitUntil" => {
            let Some(check) = op.check.clone() else {
                return Err(JumpOutcome::SendFail("waitUntil 缺少 check".into()));
            };
            let timeout = op.timeout.unwrap_or(2500);
            let interval = op.interval.unwrap_or(300);
            let started = std::time::Instant::now();
            loop {
                if check_once(ctx, &check) {
                    return Ok(());
                }
                if started.elapsed().as_millis() as u64 >= timeout {
                    break;
                }
                crate::pump();
                std::thread::sleep(std::time::Duration::from_millis(interval));
            }
            crate::log::log(
                "规则",
                &format!(
                    "等待超时（{timeout}ms）：读到 {:?}，目标 {}",
                    ctx.captured, ctx.target
                ),
            );
            if IsWindow(Some(ctx.dialog)).as_bool() {
                Err(JumpOutcome::NotConsumed)
            } else {
                Err(JumpOutcome::DialogGone)
            }
        }
        "clickList" => {
            let Some(name) = op.list.as_deref() else {
                return Err(JumpOutcome::SendFail("clickList 缺少 list".into()));
            };
            if let Some(guard) = op.when_missing.as_deref() {
                if uia_element(ctx.rule, guard, ctx.uia, ctx.dialog).is_some() {
                    return Ok(());
                }
            }
            let Some(list) = uia_element(ctx.rule, name, ctx.uia, ctx.dialog) else {
                return Err(JumpOutcome::SendFail(format!("列表 {name} 未找到")));
            };
            let min_height = op.min_height.unwrap_or(30);
            let skip = op.skip.unwrap_or(0);
            let items = crate::uia::children(&list, ctx.uia);
            let mut clicked = 0;
            for (index, item) in items.iter().enumerate() {
                let Some(rect) = crate::uia::rect_of(item) else { continue };
                if rect.bottom - rect.top < min_height || index < skip {
                    continue;
                }
                crate::uia::click((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
                clicked += 1;
                std::thread::sleep(std::time::Duration::from_millis(op.ms.unwrap_or(700)));
                if let Some(until) = op.until_exists.as_deref() {
                    if uia_element(ctx.rule, until, ctx.uia, ctx.dialog).is_some() {
                        crate::log::log("规则", &format!("点击第 {index} 项后出现 {until}"));
                        return Ok(());
                    }
                } else {
                    return Ok(());
                }
            }
            Err(JumpOutcome::SendFail(format!("点击 {clicked} 项后仍未出现目标控件")))
        }
        other => {
            crate::log::log("规则", &format!("未知动作 {other}，跳过"));
            Ok(())
        }
    }
}

unsafe fn check_once(ctx: &mut Ctx, check: &Check) -> bool {
    if let Some(name) = check.exists.as_deref() {
        if uia_element(ctx.rule, name, ctx.uia, ctx.dialog).is_none() {
            return false;
        }
    }
    if let Some(name) = check.missing.as_deref() {
        if uia_element(ctx.rule, name, ctx.uia, ctx.dialog).is_some() {
            return false;
        }
    }
    if let Some(spec) = check.read_path.as_ref() {
        ctx.captured = read_path(ctx, spec);
        if let Some(expect) = check.equals.as_deref() {
            let want = expand(expect, ctx);
            let ok = ctx
                .captured
                .as_deref()
                .is_some_and(|got| crate::dialog::norm(got) == crate::dialog::norm(&want));
            if !ok {
                return false;
            }
        } else if ctx.captured.is_none() {
            return false;
        }
    }
    true
}

/// 供外部（读当前目录）调用：按规则里的 reader 说明读一条路径。
pub unsafe fn read_by_spec(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    dialog: HWND,
    rule: &Rule,
    spec: &ReadSpec,
) -> Option<String> {
    let mut ctx = Ctx {
        uia,
        dialog,
        rule,
        target: String::new(),
        folder: String::new(),
        captured: None,
    };
    read_path(&mut ctx, spec)
}

/// 按规则说明读一条路径：可选守卫元素、可选「点开」动作、读指定元素、按指定键收起。
unsafe fn read_path(ctx: &mut Ctx, spec: &ReadSpec) -> Option<String> {
    if let Some(guard) = spec.requires.as_deref() {
        if uia_element(ctx.rule, guard, ctx.uia, ctx.dialog).is_none() {
            return None;
        }
    }
    // 展开编辑态：点面包屑末端。点一次没出现编辑框就再试一次（界面偶发未响应点击）。
    if let Some(reveal) = spec.reveal.as_ref() {
        let Some(name) = reveal.click_right.as_deref() else {
            return read_leaf(ctx, spec);
        };
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(ctx.dialog);
        for attempt in 0..2 {
            let Some(target) = uia_element(ctx.rule, name, ctx.uia, ctx.dialog) else { return None };
            let kids = crate::uia::children(&target, ctx.uia);
            let Some(last) = kids.last() else { return None };
            let Some(rect) = crate::uia::rect_of(last) else { return None };
            let offset = reveal.offset_x.unwrap_or(12);
            crate::uia::click(rect.right + offset, (rect.top + rect.bottom) / 2);
            std::thread::sleep(std::time::Duration::from_millis(reveal.wait_after.unwrap_or(400)));
            if uia_element(ctx.rule, &spec.read, ctx.uia, ctx.dialog).is_some() {
                return read_leaf(ctx, spec);
            }
            if attempt == 0 {
                crate::log::log("规则", "点面包屑末端未出现编辑框，重试一次");
            }
        }
        return None;
    }
    read_leaf(ctx, spec)
}

/// 读 `spec.read` 指向的元素值，并按 `closeKey` 收起编辑态。
unsafe fn read_leaf(ctx: &mut Ctx, spec: &ReadSpec) -> Option<String> {
    let element = uia_element(ctx.rule, &spec.read, ctx.uia, ctx.dialog)?;
    let value = crate::uia::value_of(&element);
    if let Some(key) = spec.close_key.as_deref() {
        let vk = if key == "esc" { 0x1B } else { 0x0D };
        crate::uia::key(vk);
        std::thread::sleep(std::time::Duration::from_millis(spec.wait_after_close.unwrap_or(150)));
    }
    value
}

/// 规则里的 UIA 目标元素：按类名在对话框子树里找。
fn uia_element(
    rule: &Rule,
    name: &str,
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    dialog: HWND,
) -> Option<windows::Win32::UI::Accessibility::IUIAutomationElement> {
    let spec = rule.targets.get(name)?;
    let locs = spec.locators();
    let loc = locs.first()?;
    if loc.kind != "uia" {
        return None;
    }
    let class = loc.atom.class.clone()?;
    crate::uia::find_by_class(uia, dialog.0 as isize, &class)
}
