# 发布流程

1. `powershell -NoProfile -ExecutionPolicy Bypass -File tools\verify.ps1` 全绿。
2. 改 `Cargo.toml` 的 `version`（如 `0.1.0` → `0.2.0`），提交。
3. 打包：`ctrlg.exe` + `assets/rules` + `LICENSE`，压缩成 `ctrlg-v<版本>-win-x64.zip`。
4. `gh release create v<版本> <zip> --title "CtrlG v<版本>" --notes "<更新说明>"`。
5. 改动同时写进 README 与 PRD 的对应段落。

## 规则文件的版本注意

`rules/` 首次运行会释放内置副本，**已存在的文件不覆盖**。所以打包的 zip 只带 `rules/`
的新副本；用户机器上那份如果改过，会继续生效——发布说明里要提醒「想跟随新版就删掉对应文件再启动」。
