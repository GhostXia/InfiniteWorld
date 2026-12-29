# GTS 本地 Godot MCP

已采用 .NET 编辑器、桌面版优先。游戏逻辑仍可使用 GDScript；当前工程含 C# 插件依赖，不把 Web 导出作为本阶段验收目标。

## 已安装版本

- Godot .NET 4.7.2：`.tools/godot-dotnet/Godot_v4.7.2-stable_mono_win64/`
- Godot-MCP / godot-cli 0.36.1：插件在 `gts/addons/godot_mcp/`
- GameDev-MCP-Server 9.4.2：`gts/.godot/mcp-server/win-x64/`
- SDK 使用本机 .NET 10.0.100，工程目标 `net8.0`，编译成功。
- 编辑器 ZIP 已校验官方发布 SHA-256；后端由插件校验发布的 SHA256SUMS。

Steam 标准版未修改。工程原配置备份为 `docs/setup-backups/project.godot.before-mcp`。

## 启动

在 项目根目录 执行：

```powershell
powershell -ExecutionPolicy Bypass -File .\tools\Start-Godot.ps1
```

无界面验收可加 `-Headless`。使用这个 .NET 启动入口打开 `gts`，避免 Steam 标准版无法加载 C# 插件。不要同时打开同一工程的多个编辑器实例。

插件使用 Custom 本地模式，后端随编辑器启动；服务地址 `[本地服务地址已隐去]`。已验证仅监听 `127.0.0.1` 和 `::1`。未登录云服务。项目 `.env` 保存本地地址，启动脚本设置后端自动启动环境变量。

## 编译与验收

```powershell
$env:NUGET_PACKAGES = './.tools/nuget-packages'
$env:DOTNET_CLI_HOME = './.tools/dotnet-home'
dotnet build ./gts/GTS.csproj --configuration Debug --nologo
node ./tools/Test-GodotMcp.mjs
```

验收脚本通过固定到 GTS 工程的 MCP 端点执行 initialize、tools/list 和只读节点查询。空工程没有打开场景时返回 0 results 是正常结果。

编译有 3 条上游插件停靠面板 API 弃用警告，0 个错误。首次在受限环境启动时需允许读取 NuGet 配置、系统证书和写入 Godot 用户缓存；配置未被替换。

## Codex

已使用官方 CLI 注册全局连接 `godot-gts`，并通过 `codex mcp get godot-gts` 核验：

```text
[本地服务地址已隐去]
```

当前聊天的工具列表尚未出现 Godot 工具。重启 Codex 后新建会话再检查；后端和 MCP 协议本身已独立验收。移动工程目录会改变项目 pin，需要更新 URL 和验收脚本。

注册命令：

```powershell
codex mcp add godot-gts --url [本地服务地址已隐去]
```

参考：[Godot-MCP](https://github.com/IvanMurzak/Godot-MCP/tree/v0.36.1)、[OpenAI 官方 MCP 配置说明](https://developers.openai.com/learn/docs-mcp)。
