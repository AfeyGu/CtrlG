//! 适配规则：引擎 + 规则（格式见 docs/adapters.md）。
//!
//! 当前落地范围：规则加载、匹配（窗口类 + requires 原子条件）、目标解析（win32 定位器 + 父链 + 全部候选）。
//! 步骤执行（setValue/command/…）与 UIA 定位器在后续提交里接入。

use serde::Deserialize;
use std::collections::HashMap;

use windows::Win32::Foundation::HWND;

/// 一份规则文件里的单条规则。
#[derive(Debug, Deserialize)]
pub struct Rule {
    pub schema: u32,
    pub id: String,
    #[serde(rename = "match")]
    pub matcher: Matcher,
    #[serde(default)]
    pub targets: HashMap<String, TargetSpec>,
}

#[derive(Debug, Deserialize)]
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

#[derive(Debug, Deserialize)]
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

#[derive(Debug, Deserialize)]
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
const BUILTIN: &[&str] = &[include_str!("../assets/rules/modern-open-save.json")];

pub fn builtin_rules() -> Vec<Rule> {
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
        assert_eq!(rules.len(), 1);
        let rule = &rules[0];
        assert_eq!(rule.id, "modern-open-save");
        assert!(matches(rule, "#32770", &tree()));
        assert!(!matches(rule, "#32770", &tree()[..2]));
        assert!(!matches(rule, "Notepad", &tree()));
    }

    #[test]
    fn locator_resolves_by_id_and_parent_chain() {
        let rules = builtin_rules();
        let spec = &rules[0].targets["filenameEdit"];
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
        let spec = &rules[0].targets["addressBar"];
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
