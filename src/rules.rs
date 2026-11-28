//! 适配规则：引擎 + 规则（格式见 docs/adapters.md）。
//!
//! 当前落地范围：规则加载、匹配（窗口类 + requires 原子条件）、目标解析（win32 定位器 + 父链 + 全部候选）。
//! 步骤执行（setValue/command/…）与 UIA 定位器在后续提交里接入。

use serde::Deserialize;
use std::collections::HashMap;

use windows::Win32::Foundation::HWND;

/// 一份规则文件里的单条规则。
#[derive(Debug, Deserialize, Clone)]
pub struct Rule {
    pub schema: u32,
    pub id: String,
    #[serde(rename = "match")]
    pub matcher: Matcher,
    #[serde(default)]
    pub targets: HashMap<String, TargetSpec>,
    /// 跳转步骤，按顺序执行；未列出的步骤不执行（格式见 docs/adapters.md）
    #[serde(default)]
    pub steps: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct Matcher {
    #[serde(default)]
    pub process: Option<OneOrMany<String>>,
    #[serde(rename = "windowClass", default)]
    pub window_class: Option<String>,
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
];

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
    if let Some(want) = &rule.matcher.window_class {
        if want != class {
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
    most_specific(builtin_rules(), &class, &ctrls)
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
        assert_eq!(rules.len(), 2);
        let rule = rules.iter().find(|r| r.id == "modern-open-save").unwrap();
        assert_eq!(rule.id, "modern-open-save");
        assert!(matches(rule, "#32770", &tree()));
        assert!(!matches(rule, "#32770", &tree()[..2]));
        assert!(!matches(rule, "Notepad", &tree()));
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
    const WM_COMMAND: u32 = 0x0111;
    const CBN_EDITCHANGE: usize = 5;
    let mut folder = target.to_string();
    if !folder.ends_with('\\') {
        folder.push('\\');
    }
    let target_norm = dialog::norm(target);
    let mut original: Option<String> = None;

    for step in &rule.steps {
        match step.as_str() {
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
