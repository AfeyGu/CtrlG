// 嵌入应用清单：默认声明对 Microsoft.Windows.Common-Controls v6 的依赖。
// 没有它进程加载 comctl32 v5，SysListView32 无 UIA provider（浮层条目对辅助技术不可见）。
fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest::embed_manifest(embed_manifest::new_manifest("Note.CtrlG"))
            .expect("unable to embed manifest file");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
