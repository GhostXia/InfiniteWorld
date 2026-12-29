# Godot 开源项目检索与复用评估

检索日期：2026-11-08（Asia/Taipei）
范围：Godot 2D 新项目起点、菜单、角色图集、数据/Mod 导入、美术工具、未来3D控制与相机。

## 1. 结论

**有可以使用的现成代码，但目前没有找到可确认能直接替换本项目的完整 STOMPGAME Godot 移植版。**推荐新建 Godot 工程，按需求选取小组件；不要因为找到模板就把整套系统一起引入。

- 第一原型：Godot 原生功能＋官方示例的局部做法。
- 菜单功能增多时：优先评估 Maaack Minimal，而非直接整合完整版。
- 角色包：图片＋JSON 的数据导入优先用引擎 ZIPReader/Image/JSON/AtlasTexture；通用脚本 Mod Loader 后置。
- 编辑工具：图集插件和 Pixelorama 可减少素材制作工作，但它们不是已完成的本游戏角色编辑器。
- 未来3D：Phantom Camera 和 GDQuest 控制器有参考价值；GDQuest 美术采用含非商业条款的独立许可，代码与美术必须分别选择。

## 2. 本轮做了什么、没做什么

实际执行了网页检索、GitHub API 仓库/版本核对，下载并阅读候选 README、许可证、部分 project.godot 与插件/示例源码。保存了完整提交 SHA 和来源 URL。

尚未安装 Godot、克隆完整仓库、运行这些项目或验证导出包。表中兼容声明来自维护者和配置文件，不等于本机实测。README 的“测试通过”属于作者主张，本报告不会把它改写为本轮已运行通过。

检索词包含 `stompgame godot`、Godot 2D template、Godot runtime ZIP/mod loader、sprite atlas importer、2D/3D camera、3D controller。未发现匹配结果不能证明项目绝不存在；私有或未被索引的项目未覆盖。

## 3. 候选总表

| 项目 | 可复用内容 | 代码/资产许可初筛 | 当前建议 |
|---|---|---|---|
| [Godot 官方 demo](https://github.com/godotengine/godot-demo-projects) | 生成、HUD、动画、场景与2D/3D基础示例 | 仓库 MIT，取用资源时继续查局部归属 | **优先局部参考** |
| [Maaack Minimal Game Template](https://github.com/Maaack/Godot-Minimal-Game-Template) | 主菜单、暂停、选项、制作名单及示例场景 | MIT；归属文件另列 CC BY 标志 | **菜单阶段候选** |
| [Maaack Game Template](https://github.com/Maaack/Godot-Game-Template) | 更完整菜单/加载等配套功能 | MIT；示例资源归属另核 | 与Minimal二选一，暂不采用整套 |
| [Phantom Camera](https://github.com/ramokz/phantom-camera) | Camera2D/Camera3D跟随、构图、镜头切换 | MIT | 固定镜头原型不需要，M4候选 |
| [Sprite Atlas Importer](https://github.com/spritesheetbuilder/sprite-atlas-importer) | 标准图集元数据到SpriteFrames的编辑器导入 | MIT | 参考或独立试验，非直接运行时角色加载器 |
| [Pixelorama](https://github.com/Orama-Interactive/Pixelorama) | 外部图像/帧编辑；Godot编辑工具实现参照 | MIT；附带第三方资产另核 | 作为外部工具优先，避免嵌入整套编辑器 |
| [Godot Mod Loader](https://github.com/GodotModding/godot-mod-loader) | 脚本扩展、Mod依赖和加载 | CC0-1.0 | 数据型角色包不需要；未来脚本Mod再评估 |
| [GDQuest 3D Third-Person Controller](https://github.com/gdquest-demos/godot-4-3d-third-person-controller) | 3D控制器/镜头与动画组织参考 | **代码MIT；图像和模型CC BY-NC-SA 4.0** | M4以后代码参考，受限美术不直接采用 |

## 4. 逐项复用判断

### 4.1 Godot 官方示例：最优先的局部参照

- [仓库](https://github.com/godotengine/godot-demo-projects)、[许可证](https://github.com/godotengine/godot-demo-projects/blob/master/LICENSE.md)。
- 已确认稳定示例 release/tag：[`4.7-6ad6167`](https://github.com/godotengine/godot-demo-projects/releases/tag/4.7-6ad6167)，对应 `6ad6167e0577fe3622c18546138f456b107ce93c`。
- 实际阅读了该 tag 下 `2d/dodge_the_creeps/main.gd`、`hud.gd`、`mob.gd`、`player.gd` 和 project.godot。可参考生成计时、游戏重开和HUD信号连接。
- 该示例 mob 使用 RigidBody2D；大量单位的本项目不应未经压测照搬这一建模方式。
- 发现 `2d/skeleton` 示例目录，可供未来2D骨骼阶段学习。
- README 指出 master 跟随引擎开发版。直接查询 `4.7` 分支返回404，因此建议使用上述已确认 tag，不能写“已核到4.7稳定分支”。

具体来源：[main.gd](https://github.com/godotengine/godot-demo-projects/blob/6ad6167e0577fe3622c18546138f456b107ce93c/2d/dodge_the_creeps/main.gd)、[hud.gd](https://github.com/godotengine/godot-demo-projects/blob/6ad6167e0577fe3622c18546138f456b107ce93c/2d/dodge_the_creeps/hud.gd)。

### 4.2 Maaack Minimal：已有可用菜单代码

- [仓库](https://github.com/Maaack/Godot-Minimal-Game-Template)、[LICENSE](https://github.com/Maaack/Godot-Minimal-Game-Template/blob/c94781cec2763297d77869ee1b34b2e5e368f6e6/LICENSE.txt)。
- API最新release为 v1.7.1（2026-10-29）；审阅默认分支 `c94781ce…`。
- README 面向 Godot4.7，声明4.4+兼容；project.godot配置4.7与gl_compatibility。
- 读了 `addons/maaacks_game_template/base/nodes/menus/main_menu/main_menu.gd` 和 plugin.cfg。确有菜单场景与信号；部分后台加载能力依赖额外 Scene Loader。
- 可以采用最小模板或需要的场景，但要一起核对场景、脚本、主题和输入映射的依赖，不能假设复制一个脚本就完整可用。
- ATTRIBUTION另外列有 Godot/Git标志的CC BY归属；若保留这些图片，不能只附MIT文本。

建议：M1只需开始/暂停/重开时，先原生UI；M2菜单变复杂后，在独立空工程试验这一个候选。

### 4.3 Maaack 完整模板：功能更多，首期收益不一定更高

[仓库](https://github.com/Maaack/Godot-Game-Template)，API最新release v1.7.1（2026-10-29），审阅 `5cc611f7…`。README声明4.7/4.4+兼容，配置使用Compatibility，许可MIT。

与Minimal有重叠，额外加载和配套功能会增加初次理解及集成范围。只有需要这些功能时才选择，两个版本不同时叠加。此项目不是本游戏玩法实现。

### 4.4 Phantom Camera：未来镜头系统候选

[仓库](https://github.com/ramokz/phantom-camera)、[LICENSE](https://github.com/ramokz/phantom-camera/blob/9874dfe6882724362ee10b15788f7811beb6371a/LICENSE)。提供2D/3D相机的跟随、目标构图与过渡能力，可减少未来镜头开发。

API最新release标签为 v0.11.0.4（2026-10-27）；审阅默认分支 `9874dfe6…` 的 plugin.cfg写0.11.0.3。两者不是本轮已证明一致的构建。未来采用时以选中tag的实际文件为准，并验证Godot4.7.2；当前固定镜头用原生Camera即可。

### 4.5 Sprite Atlas Importer：相关，但不能直接替代角色包系统

[仓库](https://github.com/spritesheetbuilder/sprite-atlas-importer)、[LICENSE](https://github.com/spritesheetbuilder/sprite-atlas-importer/blob/b37c04360692608d1792495f7f9de2dd4d9fe483/LICENSE)。审阅 `b37c0436…` 的 `atlas_importer.gd`、`plugin.gd` 和 plugin.cfg。

实际代码提供Phaser/TexturePacker JSON、Unity .frames.json、Sparrow XML解析到SpriteFrames的路径；`@tool`/EditorPlugin明确说明它是编辑器工具。当前STOMPGAME的固定格子PNG没有这些元数据，仍需自己的格子映射；玩家在导出游戏里选ZIP的流程也要另做。

默认分支最近提交2026-09-26，检索页只有5次提交，API无latest release。README自述在Godot4.7.2测试通过，本轮没有重跑。建议先读小段解析/AtlasTexture实现或做隔离试验，不把它直接列为已验证核心依赖。

### 4.6 Pixelorama：成熟的外部素材工具与实现参照

[仓库](https://github.com/Orama-Interactive/Pixelorama)、[LICENSE](https://github.com/Orama-Interactive/Pixelorama/blob/5b2ebf516eb084d1973078310f9b37e37ba0e0c6/LICENSE)、[release v1.2.4](https://github.com/Orama-Interactive/Pixelorama/releases/tag/v1.2.4)。

最近release为2026-11-03；README说明使用Godot4.7.1，配置声明4.7/Compatibility。可以作为外部的帧和透明图像编辑工具，也能参考Godot实现编辑工具的组织。它不是当前校准功能可直接嵌入的一小块控件，完整移植其编辑器会扩大范围。

若未来做浏览器文件交换，可沿README提供的上游链接进一步检查对应实现；本轮没有验证该第三方子项目，不把它直接列为已选依赖。

### 4.7 Godot Mod Loader：当前需求无需引入

[仓库](https://github.com/GodotModding/godot-mod-loader)、[LICENSE](https://github.com/GodotModding/godot-mod-loader/blob/2fbf7b0671aec9e1999617055e40c275214d3ae9/LICENSE)、[release v7.0.1](https://github.com/GodotModding/godot-mod-loader/releases/tag/v7.0.1)。

许可CC0-1.0；默认分支4.x-dev最近提交2026-08-21。API latest release是2025-06-11的v7.0.1，release说明兼容Godot4.1—4.3，不能由“4.x”推断已适配4.7.2。

其用途涉及代码扩展、脚本挂钩和Mod依赖，超出图片＋JSON角色包需求。首期使用Godot原生ZIP读取；未来确实需要第三方脚本改变玩法时，再进行版本与执行边界设计。

### 4.8 GDQuest 3D控制器：代码与美术分开采用

[仓库](https://github.com/gdquest-demos/godot-4-3d-third-person-controller)、[固定提交LICENSE](https://github.com/gdquest-demos/godot-4-3d-third-person-controller/blob/b3bd6e81084f568be8aa44a69a0c2b1e52e806b3/LICENSE)。

API对许可证返回NOASSERTION，手读LICENSE后确认：脚本、场景、shader等代码/引擎资源为MIT；图像纹理与3D模型为CC BY-NC-SA 4.0。不能只看到代码MIT就把附带人物模型用于计划中的商业发布。

默认分支最近提交2026-08-15，project.godot声明4.7与Forward Plus；最新release 0.1.0却来自2022-12-24。采用时要明确使用哪个提交，不能把新默认分支配置当成旧release的兼容证明。

仅在M4/M5需要3D角色移动、相机和动画组织时参考代码，并使用自制或另有适用许可的模型。当前鼠标控制脚部并不需要完整第三人称射击控制器。

## 5. 许可证与版本的落地规则

以下是本次已核到的实际区别，不构成完整法律意见：

- MIT代码采用时保留所需的版权和许可文本，并记录原文件来源；修改后的代码仍记录上游。
- CC0-1.0按原文件标识登记，不把此标识扩展到仓库引用的第三方资源。
- CC BY标志、字体、音频、模型等逐项看归属。GDQuest这一个项目已明确存在NC/SA美术条款。
- 原STOMPGAME公开网页的游戏代码和资产，本轮未核得可复用开源许可；不纳入上述MIT/CC0清单。
- Godot本身的许可不替代角色参考图、生成美术、商标/人物资产的许可判断。

未来实际引入时记录：仓库URL、tag/commit、具体复制文件、许可证、归属文件、修改内容、目标Godot版本与实际测试结果。无需为未采用的8个候选先创建依赖或安装插件。

## 6. 建议采用顺序

1. **现在**：新建空Godot工程；参考官方稳定demo的局部代码，复用原生节点。
2. **有菜单需求时**：用 Maaack Minimal 独立验证，再选择引入必要场景；若原生UI足够则继续保持。
3. **角色制作阶段**：外部使用Pixelorama按需编辑，图集导入插件先作参考；运行时角色包仍是本项目数据加载器。
4. **镜头/3D阶段**：测试Phantom Camera；GDQuest只选择适用代码，不带入受限美术。
5. **明确要开放脚本Mod时**：重新评估Mod Loader版本与接口；当前不安装。

目前没有需要一开始同时引入多个大型模板或插件的证据。

## 7. 本地研究证据

- [repositories.json](research/repositories.json)：8个仓库的完整HEAD SHA、默认分支、最新release、API许可证标识及最近提交日期。
- [source-evidence.json](research/source-evidence.json)：固定HEAD的README、LICENSE、project.godot读取记录。并非所有仓库都有根project.godot。
- [code-evidence.json](research/code-evidence.json)：部分源码和插件配置；同时保留官方4.7分支请求失败的证据。
- [official-demo-evidence.json](research/official-demo-evidence.json)：后续确认的官方4.7稳定tag及实际示例代码，解决上述分支不确定性。

- [engine-release.json](research/engine-release.json)：本方案选择的官方 Godot 4.7.2 稳定版发布元数据。

这些文件是研究快照，没有将任何候选注册为项目依赖，也没有运行下载的插件。

## 8. 需要自行实现的核心

现成项目可以节省通用开发，但目前仍需自行实现本游戏的鼠标脚部控制、压力/耐力规则、接触与附着机制、玩法目标和角色包字段。优先把这些做成一个可玩的最小场景，再决定下一块代码是否值得引入。
