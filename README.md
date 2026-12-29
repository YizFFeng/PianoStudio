# Piano Studio

**关掉力度感应以后，和弦还能有轻重，旋律还能唱起来吗？**

Piano Studio 从这个问题开始。把电钢琴接上 Windows，戴上耳机，弹一段熟悉的旋律。松开手，琴声渐渐消散，刚才弹过的音符沿着琴键向上飘。喜欢这一遍，就把它录下来。

## 两种手感

| 模式 | 适合什么时候用 |
| --- | --- |
| 经典触键 | 想自己控制每个音。保留琴发来的原始力度和 CC64 踏板信号。没有踏板时，可把松键后的延音设在 0–3000 毫秒。 |
| 柔和连奏 | 想专心弹旋律。即使琴只发固定力度，也会根据演奏上下文调整力度和延音，配合琴弦共振、琴体共鸣、重复音变化和音乐厅 II 空间效果。 |

智能力度是演奏表达的估计，无法还原琴没有发送的触键信息。

## 精简版更新

- 自动保存音量、触键模式、松键延音、设备和本地音色路径。点「重置默认」可恢复初始设置，保留录音。
- 内置映射的柔和连奏在 44.1 / 48 kHz 下加入和弦平衡、自然延音、乐句力度变化和起音细节。录音会保留处理后的声音。
- 外部 SFZ 沿用通用演奏路径。针对特定钢琴的逐键校准需要配套采样和映射，公开版没有附带这些素材。仓库里的 Play.sfz 是开发示例，请勿直接复制到运行目录作为通用音色。

## 开始弹奏

这是 Windows 11 x64 源码版。**请自备有权使用的 SFZ 音色和它引用的采样**。仓库不含钢琴录音、私人演奏或运行库。

1. 按下方步骤构建，连接 USB MIDI 键盘，启动程序。
2. 在设置里选 MIDI 输入和 WASAPI 输出，点「导入本地 SFZ」。保持音色文件夹结构完整，下次启动会尝试加载上次选择的文件。建议先用耳机、小音量试音。
3. 开始演奏。键盘与彩色瀑布覆盖 A0–C8，实际发声范围取决于音色。录音保存到程序旁的 Recordings 文件夹，可在软件内回听。预览时暂停实时演奏。

### 从源码构建

准备 Visual Studio 2022 C++ 桌面开发工具、Windows SDK、WebView2、Rust stable MSVC x64、Node.js 22.12+ 和 CMake。

从 [sfizz 1.2.3](https://github.com/sfztools/sfizz/releases/tag/1.2.3) 获取含依赖的源码。在其根目录执行

~~~powershell
cmake -S . -B build -A x64 -DSFIZZ_SHARED=ON -DSFIZZ_JACK=OFF -DSFIZZ_RENDER=OFF -DSFIZZ_TESTS=OFF -DSFIZZ_USE_SNDFILE=OFF
cmake --build build --config Release
~~~

将生成的 sfizz.lib 放入本仓库 native 目录。回到本仓库根目录执行

~~~powershell
npm ci
npm run build
cargo build --release --locked --manifest-path src-tauri/Cargo.toml --bin piano-studio
~~~

将同一次构建生成的 sfizz.dll 放到 src-tauri/target/release/piano-studio.exe 旁。选择可写目录运行。日常演奏无需联网。

## 给开发者

- src 提供 Vue 3 界面与音符瀑布。src-tauri/src 负责 MIDI 输入、有界队列、触键处理、音频输出和录音。native/bridge.cpp 通过 C ABI 连接 sfizz。
- Play.sfz 是可选的专用映射示例。它为 C2–C7 的 61 个采样设计，向下移调补 15 键，向上补 12 键。偏移和调音参数依赖原始素材。原型参考 [AutoPiano](https://github.com/AutoPiano/AutoPiano)，未附带其采样。普通 SFZ 请直接导入，无需套用该映射。
- 依赖版本见 Cargo.lock 和 package-lock.json。部分音频测试依赖本地专用采样与 PIANO_FIXTURE，纯源码检出无法复现全部测试。延迟请以实际设备测量为准。

## 许可

© 2026 YizFFeng · [个人软件非商业相同方式共享许可证 1.0](LICENSE)

允许按许可免费学习、修改及非商业分享。发布改版须署名、注明修改、沿用相同许可并公开对应源码。商业使用需事先取得书面授权。第三方组件按各自许可使用，见 [sfizz 许可](native/LICENSE) 与 [第三方声明](native/notices)。
