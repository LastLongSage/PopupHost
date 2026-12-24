# PopupHost

Windows x64，Rust + CPUI。翻译是 CLI 的一个用途。PopupHost 通过 Axum 接收纯文本，使用 CPUI Waker 在新内容到达时刷新，独立于模型和 SQLite。

## 正式部署

当前 Windows 部署目录为 `D:\App\popups`，MioClip 扩展默认调用其中的 `cli.exe`。测试命令如下。

```powershell
& 'D:\App\popups\cli.exe' -i 'The morning train arrived at the station five minutes early.'
```

- 目录中保存两个 Release 程序、`render.ps1`、`alert.ps1`、`translation.json`、`cli.conf`、`cache.sqlite`、`settings.json`、`size.json` 和扩展安装包。
- 当宿主目录已有 `settings.json` 时，宿主从同目录读写外观设置与窗口大小。新部署时可建立内容为 `{}` 的文件启用此行为。`POPUPHOST_HOME` 设置后优先使用指定目录。本机接口令牌默认仍在 `%LOCALAPPDATA%\PopupHost\token`。
- `"tokenkey": "wincred:newapikey"` 会使用当前用户凭据管理器中的 Windows 通用凭据。目标名为 `PopupHost/<主机>:<端口>/newapikey`，端口取自配置的模型 URL。可在 Windows 凭据管理器中更新密码。迁移至其他用户或主机时需重新配置凭据。
- 更新前从托盘退出 PopupHost，运行 `./build.ps1 -Destination D:\App\popups`，保留已有配置和缓存。双击部署目录中的 `popuphost.exe` 或从 MioClip 发起翻译即可重新启动。

## 开发目录使用

把 dist 中的 `cli.exe`、`popuphost.exe` 和 `cli.conf` 放在同一可写目录，需要自定义翻译布局时一并复制 `translation.json`。用 UTF-8 编辑 cli.conf，填写服务的完整 Chat Completions URL、tokenkey 和 model。然后在项目根目录运行

```powershell
.\dist\cli.exe -i "The first snow fell overnight."
```

- tokenkey 只写密钥，不加 Bearer。免鉴权的本地模型填空字符串。
- 也可以设置 `"tokenkey": "env:newapikey"`。CLI 会从当前进程环境读取 `newapikey`，缺失时不发送请求。通过 MioClip 启动时，MioClip 也需要继承该环境变量。
- parameters 是请求体中的其他模型参数，如 temperature、max_tokens。model、messages、stream 由 CLI 设置。
- prompt 作为 system 消息，{target_language} 替换为目标语言。如果没有占位符，会在末尾附上目标语言。源语言由模型判断。输入原样作为 user 消息发送。支持 OpenAI 兼容的 SSE 和 application/json 响应。
- 可选的 `"icon": "translate.png"` 指定图标。相对路径从 cli.exe 所在目录解析。省略或留空时，使用布局中的图标或 CLI 内嵌图标。图标仅发送给本机宿主，不参与模型请求或缓存匹配。
- CLI 首次调用自动启动同目录 popuphost.exe。每次调用独立开窗，原文和译文可选中复制、分别滚动。拖动自绘标题栏移动窗口，拖动边缘或角落调整大小。右上角提供固定、最小化和关闭。未固定的弹窗失焦时自动关闭。固定后即使切换应用或打开新弹窗也会保留，直到手动关闭。固定不改变窗口的层级。关闭窗口不退出宿主，正常关闭会保存窗口大小。更新程序前从托盘菜单退出 PopupHost。
- cache.sqlite 明文存储原文、译文及匹配设置。原文是主键，URL、模型、参数、目标语言或提示词不同会重新请求并在成功后覆盖。清空缓存时先等 CLI 退出再删除该文件。不要分享包含个人密钥或缓存的目录。

## CLI 翻译布局

`cli.exe -i "…"` 每次调用时读取同目录的 [translation.json](translation.json)，使用 `POST /v1/render` 创建窗口。该文件不存在时使用内置模板。可调整元件顺序、字号、权重、颜色分区和按钮。保留两个唯一的文本框 ID。

- `source` 的正文替换为原始选文。
- `result` 的正文初始化为空，标签中的 `{target_language}` 替换为配置的目标语言。流式响应使用 `append`，缓存和普通 JSON 响应使用 `replace`，失败使用 `error`，均显式指定 `id: "result"`。完成时发送 `complete`。

例如，在 `body` 末尾加入下列按钮行即可复制当前译文。编辑布局不影响缓存匹配，无需重启宿主。窗口固定、失焦及按钮动作由 PopupHost 处理。模型密钥只由 CLI 读取。

```json
{
  "type": "row",
  "children": [
    {"type":"spacer"},
    {"type":"button","label":"复制译文","action":"copy","target":"result"}
  ]
}
```

`cli.conf` 的图标优先于模板图标，最后回退到 CLI 内嵌图标。布局 JSON 无效或缺少必要文本框时 CLI 会在请求模型前报告错误。

## 宿主设置和系统托盘

直接运行 `popuphost.exe` 或左键单击托盘图标即可打开设置。再次运行会唤起同一个实例。右键菜单提供设置和退出。使用 `popuphost.exe --background` 可以只启动后台服务，CLI 自动启动时也使用这个模式。

- **外观** 支持跟随系统、浅色、深色，可分别调节上下栏字号和上栏占比。
- **窗口行为** 支持新弹窗默认固定和尺寸记忆。关闭记忆后，可指定新弹窗的初始宽高。图钉只控制当前弹窗。取消固定后，下一次失焦会关闭该窗口。
- **接口与认证** 可复制本机 HTTP 地址、复制当前 Bearer Token 或确认重置。重置立即生效，使用旧令牌的请求会返回 401，进行中的流可能中断。这里管理的是本机展示接口令牌，与模型服务密钥无关。
- 未启用同目录配置时，主题和窗口设置点击保存后写入 `%LOCALAPPDATA%\PopupHost\settings.json`，记忆的窗口尺寸另存为 `size.json`。关闭设置窗口保留后台服务，退出托盘程序会关闭所有展示窗口。

## MioClip 划词翻译

安装 [MioClip 扩展](ext/README.md) 后，选中文字并点击「翻译」，即可通过同一份 CLI 配置和缓存显示译文。

## 声明式渲染

启动宿主后，POST `/v1/render`，发送 UTF-8 JSON 和与其他接口相同的 Bearer Token。响应为 `{"id":1}` 这样的会话编号。每次请求创建独立窗口。根节点的 `body` 从上到下排列，`row` 从左到右排列。窗口标题栏、固定、失焦、主题和尺寸行为均由宿主管理。

```powershell
Set-Location D:\App\popups
.\render.ps1                               # 默认载入 examples/render.json
.\render.ps1 .\examples\alert.json
.\render.ps1 -Json '{"body":[{"type":"text","text":"已完成"}]}'
```

[任务报告](examples/render.json) 展示两个文本框及右对齐按钮。[提示窗](examples/alert.json) 只需要一个文本框和一行按钮。[翻译布局](examples/translation.json) 使用两个独立的文本框。示例只渲染调用方提供的内容，不触发模型。

| 位置 | 属性 | 行为 |
|---|---|---|
| 根 | `title`, `icon`, `width`, `height` | 可选。图标格式见下文，宽 300–4096，高 160–4096。指定任一尺寸时不覆盖记忆尺寸 |
| 根 | `body` | 1–32 个 `text` 或 `row` |
| `text` | `id`, `text`, `label` | 只读正文和可选小标题。需要更新或复制时指定唯一 ID。正文也可写作 `content` |
| `text` | `font_size`, `muted`, `selectable` | 字号 10–64，浅底分区默认关闭，默认允许选中文字 |
| `text` | `weight` | 1–100 的相对高度权重。先分配按钮行，再按权重分配余下空间。省略时各为 1，两个文本框都不设权重时沿用宿主的上下栏比例 |
| `text` | `streaming`, `follow` | 设为流式时需要 ID，显示等待标记并默认跟随末尾。`follow` 可以单独覆盖跟随行为 |
| `row` | `children` | 1–8 个行内元件。可写作 `div`。行内仅支持 `spacer` 和 `button`，不再嵌套 |
| `spacer` | 无 | 占用行内剩余空间，用于按钮对齐 |
| `button` | `label`, `primary`, `action`, `target` | `primary:true` 为主按钮。动作仅支持 `close` 关闭本窗口，或 `copy` 复制 `target` 指向的文本框当前内容 |

更新时，URL 中的 ID 是窗口会话编号，JSON 中的 `id` 是文本框 ID。省略文本框 ID 时默认使用 `result`。可更新任意具名文本框，`streaming` 只控制显示。静态布局只需一次请求。调用 `complete` 会结束整个会话的更新，后续写入返回 409。文本框或窗口不存在时返回 404。

```powershell
Set-Location D:\App\popups
$id = (.\render.ps1 .\examples\translation.json).id
$base = "http://127.0.0.1:17680/v1/sessions/$id"
$token = Get-Content "$env:LOCALAPPDATA\PopupHost\token" -Raw
$headers = @{ Authorization = "Bearer $token" }
function Update-PopupText($op, $field, $text) {
    $json = @{ id=$field; text=$text } | ConvertTo-Json -Compress
    Invoke-RestMethod "$base/$op" -Method Post -Headers $headers -ContentType 'application/json' -Body ([Text.Encoding]::UTF8.GetBytes($json))
}
Update-PopupText replace source 'It snowed last night.'
Update-PopupText append result '昨晚'
Start-Sleep -Milliseconds 350
Update-PopupText append result '下雪了。'
Invoke-RestMethod "$base/complete" -Method Post -Headers $headers
```

旧接口 `/v1/sessions` 和 `/v1/alert` 在宿主内构造同一套元件。前者预置 `source` 和 `result`，后者创建后就标记完成。客户端无需改动。

## 普通提示窗

在 PowerShell 中调用，宿主未运行时脚本会自动启动同目录的 popuphost.exe。

```powershell
& 'D:\App\popups\alert.ps1' '报告已生成，共处理 128 条记录。' -Title '任务完成'
```

其他程序可直接向 `http://127.0.0.1:17680/v1/alert` 发送 POST 请求。使用下文相同的 Bearer Token 和 application/json 请求体。

```json
{"title":"任务完成","message":"报告已生成，共处理 128 条记录。"}
```

只有 `message` 必填，空白正文返回 400。省略 `title` 时显示「提示」，`icon` 可按下方会话图标格式传递。接口立即返回 `{"id":1}` 这样的会话编号，不等待用户确认。每个提示独立开窗，沿用固定和失焦规则，点击「确定」关闭。提示无需追加内容或发送 complete，不会改写双栏弹窗的记忆尺寸。

## 单独使用本机 API

运行 popuphost.exe 后，无窗口时也可请求。默认地址为 http://127.0.0.1:17680，鉴权令牌在每次宿主启动时生成，和模型密钥相互独立。以下示例无需模型。

```powershell
$base = 'http://127.0.0.1:17680/v1'
$token = Get-Content "$env:LOCALAPPDATA\PopupHost\token" -Raw
$headers = @{Authorization = "Bearer $token"}
function Send-PopupText($path, $payload) {
    $body = [Text.Encoding]::UTF8.GetBytes(($payload | ConvertTo-Json -Compress))
    Invoke-RestMethod "$base/$path" -Method Post -Headers $headers -ContentType 'application/json' -Body $body
}
$id = (Send-PopupText sessions @{source='Hello, world!';source_label='原文';result_label='译文'}).id
Send-PopupText "sessions/$id/append" @{text='你好，'}
Start-Sleep -Milliseconds 500
Send-PopupText "sessions/$id/append" @{text='世界！'}
Invoke-RestMethod "$base/sessions/$id/complete" -Method Post -Headers $headers
```

每次 POST /v1/sessions 都会创建独立的居中窗口。即使内容相同也不会复用旧窗口。新窗口获得焦点时，原先失焦的未固定弹窗会关闭，已固定的窗口可以重叠。并发请求通过返回的 id 区分。complete 结束流，但会话保留到窗口关闭。达到 32 个窗口时，新的创建请求返回 429。

GET /v1/health 检查服务。失败时用 POST /v1/sessions/{id}/error 传入与 append 相同的 text 字段。完成后继续追加返回 409，窗口关闭后返回 404。最多同时打开 32 个会话，单次请求体上限 1 MiB，每个窗口的文本框正文合计上限 2,000,000 字节。POPUPHOST_HOME 可覆盖令牌和 size.json 的目录，POPUPHOST_PORT 可改端口，两个进程需一致。

创建会话时可选传 `icon` 字段。接受标准 Base64 或带 `data:image/png;base64,` 前缀的 PNG 数据，要求正方形、边长 1 至 256 像素，编码后不超过 350,000 个字符。标题栏和窗口使用同一图标。省略时使用内置图标。宿主不读取调用方路径。示例沿用上面的 PowerShell 函数。

```powershell
$icon = [Convert]::ToBase64String([IO.File]::ReadAllBytes((Resolve-Path .\translate.png).Path))
$id = (Send-PopupText sessions @{source='Hello';source_label='原文';result_label='译文';icon=$icon}).id
```

## 构建和测试

在安装 Rust stable、Visual Studio C++ 桌面开发工具及 Windows SDK 的 x64 开发者 PowerShell 中运行。若默认工具链缺少 msvcrt.lib 或 stdarg.h，请选用完整的 VS 2022 x64 开发环境。

```powershell
.\build.ps1
cargo test --release
cargo clippy --release -- -D warnings
node tests/smoke.mjs
pwsh -NoProfile -File tests/focus.ps1
```

构建脚本保留目标目录中已有的 cli.conf、translation.json 和缓存。最后两项需要 PowerShell 7，其中 smoke.mjs 还需要 Node.js 24 和交互式 Windows 桌面，在 target 下创建独立测试目录，启动临时弹窗和模拟模型，检查缓存、配置切换、调整大小和常驻进程复用。
