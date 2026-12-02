# 零感卷轴

面向长文与日常 Markdown 写作的 Windows 和 Android 应用。支持小说分章、Markdown 原位渲染、只读阅览、双页对照和加密多端同步。

## 下载

从 [GitHub Releases](https://github.com/tlxxxx/zerosense-scroll-re/releases/latest) 选择一种发行包。

| 发行包 | 使用方式 |
| --- | --- |
| Windows x64 安装版 | 运行 `windows-x64-setup.exe` 对应的安装包。 |
| Windows x64 免安装版 | 双击 `windows-x64-portable.exe` 对应的文件。依赖系统 WebView2，文库保存在当前用户的应用数据目录。 |
| Android APK | 安装签名 APK。支持 Android 8.0 及以上，包含 ARM64 和 x86_64。 |

## 多端同步

在每台设备创建或登录本机账户，从「文库 → 多端同步」进入。文稿、小说、章节、分组及快捷键都包含在加密同步包中。各设备共用同步口令，各自管理本机账户密码和恢复密钥。

- **本地导入导出**。导出 `.zsv` 后，通过 U 盘、局域网传输或系统分享带到另一台设备。在目标设备导入并输入同一同步口令。导入会替换当前文库，提交前会创建本机快照。
- **WebDAV**。填写已存在目录下的完整 HTTPS 文件地址，例如 `https://dav.example.com/writing/zerosense.zsv`，再保存用户名和密码或应用密码。覆盖已有云端文件时，服务器需要提供强 ETag 并支持条件写入。
- **OneDrive 和 Google 云端硬盘**。在应用里选择「登录并授权」。OneDrive 打开浏览器，请在网页上输入应用显示的登录代码。Google 云端硬盘在 Windows 上打开浏览器，在 Android 上打开 Google 授权界面。各设备须选择相同的云账号及应用注册。已授权的应用同步目录使用固定文件名 `zerosense.zsv`。以前手动存放在网盘其他目录的同步包可通过「本地加密导入导出」导入，再上传到应用同步目录。

「上传」以本机文库替换云端同步包。「下载」以云端同步包替换本机文库。登录本机账户时，如果尚未设置备份目录，应用会提醒选择。下载验证云端同步包后，会在该目录写入一份独立的加密 `.zsv` 备份，备份成功后才更新本机文库。需要恢复时，可用下载时填写的同步口令导入该备份。每次上传或下载结束都会弹窗提示。

WebDAV 连接信息和云盘授权以当前本机文库密钥加密保存。同步口令由用户输入，不会随包发送或保存在连接设置中。

### 云盘 OAuth 配置

- **OneDrive**。在 Microsoft Entra 注册支持目标 Microsoft 帐户类型的公共客户端应用，启用公共客户端流，并设置 Microsoft Graph 委托权限 `Files.ReadWrite.AppFolder`。构建时可设置 `ZEROSENSE_ONEDRIVE_CLIENT_ID`，也可以在授权界面填写注册所得的应用客户端 ID。[注册和授权流程](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-device-code)
- **Google 云端硬盘**。在同一个 Google Cloud 项目启用 Drive API、配置 OAuth 同意屏幕，并为 Windows 创建「桌面应用」客户端。构建 Windows 版本时可设置 `ZEROSENSE_GOOGLE_CLIENT_ID` 和 `ZEROSENSE_GOOGLE_CLIENT_SECRET`，也可以在授权界面填写这两项。为 Android 添加对应包名 `cn.zerosensescroll.writer` 和 APK 签名证书 SHA-1 的 Android OAuth 客户端。Android 设备需要 Google Play 服务。[桌面授权](https://developers.google.com/identity/protocols/oauth2/native-app) · [Android 授权](https://developer.android.com/identity/authorization)

## 小说与章节

- 点击「新建小说」可同时输入小说名称和首章名称。添加后续章节时会建议一个默认章名，可以直接更改。
- 写章节时，顶部书名旁的铅笔可重命名所属小说。右上角的铅笔用于重命名当前章节，也可直接编辑正文上方的标题。确认后，列表和作品目录会同步显示新名称，正文自动保存。
- 点击顶部书名可打开作品目录。搜索会匹配小说名称、章节名称和正文，命中的章节会在所属小说下展开。
- 用文库中的分组整理作品和文稿。章节可以跟随小说的分组，也可以额外归入其他分组。

## 写作导出

在写作区工具栏点击下载图标。从小说页可导出整部作品，从章节页可选择整部作品或当前章节，从文稿页可导出当前文稿。应用会先保存当前编辑，再询问文件保存位置。

| 格式 | 整部作品的章节结构 |
| --- | --- |
| EPUB (`.epub`) | 独立章节页面和内置目录，按作品目录顺序阅读。 |
| PDF (`.pdf`) | 每章从新页开始，阅读器可通过书签跳转。内嵌 Noto Sans SC 字体。 |
| Word (`.docx`) | 章名使用「标题 1」，可在 Word 的导航窗格中跳转。 |
| Markdown (`.md`) | 一级书名、二级章名，正文标题排在章名之下。 |
| TXT (`.txt`) | UTF-8 纯文本，章名独占一行，自定义章名自动补上「第 N 章」前缀。 |

TXT 和 Markdown 的章节识别由阅读器的分章规则决定。PDF 和 Word 将正文排成可读文本，包括段落、正文标题、列表和代码，复杂 Markdown 排版以 EPUB 或 Markdown 导出为准。

## Markdown 语法速查

在文稿或章节里，点击编辑器工具栏的「Markdown」，或按 `Ctrl + Shift + M`。速查面板提供 13 个示例，点击「插入」即可将示例放进正文。预先选中文字时，粗体、斜体、删除线、高亮等格式可用于选区。插入后可用 `Ctrl + Z` 撤销。

脚注引用放在正文光标处或选区末尾，定义添加到文末，编号自动避开已有脚注。

## Markdown 显示模式与对照

- 「源码」按输入显示 Markdown 字符和换行，可以直接编辑。
- 「即时渲染」把正文直接排版。点击段落可在原位编辑该段的 Markdown，切换段落或按 `Esc` 后，该段恢复排版。可用「继续写作」添加新段落。
- 「阅读」显示排版后的正文，标题、分组、正文和任务勾选均为只读。
- 编辑器右上角的「分页对照」小开关为同一篇文稿或同一章节打开对照页。对照页可以单独选择源码或阅读。窗口宽时两页并排，窗口窄时可切换「主页面」和「对照页」。
- 应用内支持表格、任务列表、脚注、代码块、`==高亮==`、公式和 `[toc]`。目录可以跳转到正文标题，外部图片以替代文字显示。

## 快捷键和全屏

- 工具栏的「快捷键」和「设置 → 快捷键设置」可查看所有默认键位。常用键包括 `Ctrl + Shift + M` 语法速查、`Ctrl + B` 粗体、`Ctrl + I` 斜体、`Ctrl + S` 保存及 `F11` 全屏。全屏时按 `Esc` 返回窗口模式。
- 选中命令后可以直接按组合键或手输。清空后保存可解除绑定，支持恢复单项或全部默认。自定义键位跟随当前加密账户。
- 应用内快捷键仅在当前窗口获得焦点时响应。WebView2 的刷新、查找、打印等浏览器热键已关闭。Windows 系统热键以及其他程序注册的系统级全局热键由 Windows 分发。

## 快照、恢复与迁移

登录后从左下角「备份与导入导出」进入。

- 手动创建加密快照；解锁期间每 15 分钟保存并生成快照（编辑保存也会检查是否到期），保留最近 20 份。退出应用或锁定期间不运行定时备份。
- 快照保存在应用数据目录的 `vaults/snapshots/<账户 ID>/` 下，不包含明文。可在同一账户中从列表恢复，恢复前自动另存现状。快照依赖本机账户索引与密钥；迁移整个加密账户时需要一并保留整个 `vaults` 目录，单个快照不等于独立可迁移的账户备份。
- 当前单篇/章节、整部小说、指定分组或全部正文可合并导出为 `.md`、`.txt`、`.epub`、`.pdf`、`.docx` 或 `.html`。HTML 将 Markdown 转为网页，可在浏览器中阅读和打印。
- 支持多文件及递归文件夹导入 UTF-8 的 `.md`、`.txt`、`.html/.htm`。HTML 转为 Markdown；每个文件成为一篇普通文稿或所选小说的一章，归入所选分组。文件夹当前按文件路径排序导入，不自动重建树形分组。
- 单篇导入上限 8 MiB，总计和加密文库上限 64 MiB；目录深度最多 20 层，文件最多 5000 个。符号链接跳过。批量导入全部校验完成后一次写入，写入前保存现有文库快照。
- 导出是明文，请自行选择存放位置；HTML 导出不执行原始 HTML/脚本，不加载远程图片或链接。

## 隐私与账户

- 每个本机账户使用独立随机数据密钥；账户密码经 PBKDF2-HMAC-SHA256 派生密钥后，仅用于加密包装数据密钥。
- 文库 JSON 使用 AES-256-GCM 加密，正文、标题、目录和章节一并加密写入本机应用数据目录，临时文件完成写入和刷新后再替换目标文件。
- 密码和数据密钥不写入前端存储。退出账户时清除当前会话密钥；关闭应用时由进程释放密钥。
- 注册时生成一次性恢复密钥。它单独加密包装数据密钥，可在本机重设账户密码；恢复密钥本身不保存在账户索引中。
- 支持验证当前密码后修改密码。此版本为离线本机账户，恢复使用一次性密钥，不包含邮箱绑定或云端账户服务。
- 文库默认保存在本机。主动启用同步时，云端保存的是由同步口令加密的快照。

## 开发

使用 Node.js 22 或以上及 Rust stable。Windows 需要 MSVC、Windows SDK 和 WebView2。

```powershell
npm ci
npm run tauri dev
npm run tauri -- build --bundles nsis
```

Android 需要 JDK、Android SDK 36、NDK 和 Gradle Wrapper 下载权限。设置 `JAVA_HOME`、`ANDROID_HOME` 和 `NDK_HOME` 后运行：

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
npm run tauri -- android build --apk --target aarch64 x86_64 --ci
```

Android 发布前用自己的签名密钥对 APK 签名。运行 `npm test` 和 `cargo test --manifest-path src-tauri/Cargo.toml --locked` 可执行自动测试。

