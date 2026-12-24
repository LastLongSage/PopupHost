# MioClip 划词翻译

选中文字，点击 MioClip 工具条上的「翻译」。扩展通过 `mioclip.spawn` 异步调用 `cli.exe -i`，原文作为单独参数传递。仅选中时不会触发模型请求。扩展不替换选区，不写入剪贴板。

## 安装与配置

1. 在 MioClip 的扩展中心导入 [PopupHostTranslate.mioclipextz](PopupHostTranslate.mioclipextz)。开发时也可直接复制整个 `PopupHostTranslate.mioclipext` 文件夹到 `%LOCALAPPDATA%\com.unifan.mioclip\extensions\`，然后退出并重新启动 MioClip。两种方式任选其一。
2. 在「PopupHost 翻译」设置中选择 `cli.exe`。默认路径为 `D:\App\popups\cli.exe`。程序移动后需更新此项。
3. 在 CLI 同目录的 `cli.conf` 配置模型和密钥，并保留 `popuphost.exe`。无需在 MioClip 输入密钥。缓存命中时直接显示已有译文，否则 CLI 会把选文发送给配置的模型。原文和译文保存在 `cache.sqlite` 中。

CLI 通过 `/v1/render` 创建窗口，默认按同目录 `translation.json` 渲染。编辑该文件可调整展示布局，无需更新扩展或重启 MioClip。

## 开发

在仓库根目录运行 `./ext/package.ps1`，归档只包含清单与动作脚本。构建主程序后运行 `node tests/smoke.mjs`，测试用模拟的 MioClip 接口调用实际 CLI 和窗口，模型请求只访问本机的测试服务。

适配 [MioClip 0.3.1 扩展接口](https://github.com/mioclip/mioclip/blob/v0.3.1/docs/EXTENSIONS.md)，外部脚本字段以[该版本的清单解析器](https://github.com/mioclip/mioclip/blob/v0.3.1/crates/mioclip-ext/src/model.rs)为准。
