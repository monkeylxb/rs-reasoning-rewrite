# RS 推理强度映射

独立网关插件 `personal.reasoning-rewrite`。在 RS 的 `request` 阶段按客户端模型名匹配，单次映射推理强度，也可为缺少该字段的请求补充默认档位。插件不改模型名、不调用外部服务，也不修改 RS 全局配置

![推理强度映射设置与单次匹配预览](docs/chain.png)

[默认设置](docs/settings.png) · [窄屏深色模式](docs/mobile.png) · [下载最新版本](https://github.com/monkeylxb/rs-reasoning-rewrite/releases/latest)

## 安装

支持 RS 3.54.0 及以上版本（不设上限）；RC 版本按 RS 插件管理的兼容性确认流程启用。要求清单 v2、RPC v9、middleware v7 和 management v2。本插件只挂 `request` 阶段；该阶段的只读 `account_relation` 由宿主固定为 `unknown`，插件不按账号关系分支

**从 GitHub 安装** 在 RS「插件管理」选择 GitHub 来源，填写 `monkeylxb/rs-reasoning-rewrite`，标签留空获取最新稳定版，或填写 `v0.1.4` 安装此版本

**从 v0.1.3 升级** 在插件管理中安装 v0.1.4，将原实例切换到新版本。模型范围和已有规则保留。本版按 RS 3.70.0 的 RPC v9 与 middleware v7 重建，配置格式与映射规则不变

**从 v0.1.0、v0.1.1 或 v0.1.2 升级** 在插件管理中安装 v0.1.4，将原实例切换到新版本。模型范围和已有规则保留。v0.1.0 和 v0.1.1 的旧配置在读取时会按默认值增加并启用“未传字段 → high”；v0.1.2 已包含此规则，升级时沿用当前配置，不会重复增加。若不希望补充缺省强度，可在管理页停用或删除该规则并保存。补充推理强度可能改变上游耗时和用量

**回退提醒** v0.1.2 保存的配置增加了 `missing` 字段，旧版插件无法读取这个字段。计划回退时，请先备份旧配置。只想恢复原有映射行为时，直接停用“未传字段”即可

**手动安装** 从 [Releases](https://github.com/monkeylxb/rs-reasoning-rewrite/releases) 下载与 **RS 服务端或容器** 匹配的安装包及同名 `.sha256` 文件

| 平台 | 文件名后缀 |
| --- | --- |
| Linux x86_64，glibc ≥ 2.28 | `x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64，glibc ≥ 2.28 | `aarch64-unknown-linux-gnu.tar.gz` |
| Apple 芯片 Mac | `aarch64-apple-darwin.tar.gz` |

在下载目录运行 `shasum -a 256 -c *.sha256` 校验，在 RS「插件管理」上传对应的 `.tar.gz`。GitHub 自动生成的 Source code 压缩包不能直接安装

**确认启用** 插件以宿主身份运行，确认来源、版本、平台和摘要后再安装。RS 可能自动启用，默认覆盖全部模型。确认已绑定 `request`，打开「推理强度映射」，用「映射预览」核对修改后保存。若要暂停全部改写，可在 RS 停用插件

## 规则

- 默认将 `"none"`、空值、未传字段分别映射为 `"high"`。空值包括空字符串、纯空白和显式传给强度字段的 JSON `null`。其他非字符串和未命中的档位原样通过
- 模型范围按 RS 全局映射前的模型 ID 精确匹配。客户端使用别名时填写别名。多个 ID 可以用中英文逗号或空格分隔
- 支持新增、删除、独立启停及自定义档位。同一传入值只能出现一次。例如同时启用 `none → high` 和 `high → xhigh` 时，传入 `none` 的插件输出为 `high`。第二条仅作为演示，首次安装不启用
- `/v1/responses` 的 HTTP、SSE 和 WebSocket 请求处理顶层 `reasoning.effort` 及 `input` 中各条 `configuration_update` 的同名字段，不递归改写消息、工具或元数据。没有强度时补充顶层 `reasoning.effort`，保留已有 `summary` 等属性。请求带有非空 `previous_response_id` 或更新项已有强度字段时跳过补充，显式值仍按规则映射
- `/v1/chat/completions` 优先处理显式 `reasoning_effort`，包括 null。缺少这个字段时处理扩展字段 `reasoning.effort`。两者都缺失时补充 `reasoning_effort`
- 模拟请求只计算插件输出。RS 下游仍会执行内置兼容逻辑，可能把 `none` 改成 `low`。自定义档位不会自动检查上游支持情况，目标不受支持可能导致请求失败

## 配置与故障处理

管理页面通过 RS 宿主桥访问 `GET/POST api/config`。配置保存在当前实例的私有状态，按版本写入。多人同时操作遇到冲突时先保留自己的修改，再重新加载并合并。重置恢复上次读取或保存的配置。配置字段顺序不同不会触发“尚未保存”。管理 API 的 `config.missing` 是独立规则，示例为 `{"enabled":true,"to":"high"}`。省略时采用默认值，传 `null` 表示删除

请求处理时读取宿主私有状态的版本。版本未变则复用本进程已编译的规则；版本变化，包括其他 Gateway 或其他进程保存后，就重新加载规则。管理页重新加载或本进程成功保存后立即更新本进程的规则。读取失败时该次请求原样交给下一层，下一次重试读取

## 开发与验证

使用 Rust 1.99.1、Node.js 24、pnpm 11。SDK 和打包工具对应 [RS v3.70.0 / e110812f](https://github.com/zyycn/codex-proxy-rs/tree/e110812fe1b6726459ce709ec11e7cb4f59c9643)。在本目录执行以下命令

```sh
corepack pnpm --dir frontend install --frozen-lockfile
corepack pnpm --dir frontend run build
cargo fmt --manifest-path backend/Cargo.toml -- --check
cargo clippy --manifest-path backend/Cargo.toml --locked --all-targets --all-features -- -D warnings
cargo test --manifest-path backend/Cargo.toml --locked
cargo build --manifest-path backend/Cargo.toml --locked --release
node verification/protocol-test.mjs backend/target/release/reasoning-rewrite --bench
```

`corepack pnpm --dir frontend run dev` 仅在本地开发模式且无宿主桥时使用模拟配置，演示数据保存在当前浏览器标签页。截图来自构建后的页面和模拟管理桥

协议测试启动本机插件进程，模拟 RS 的握手、私有状态、配置冲突、重启及中间件回调。可选的 `--bench` 对各尺寸串行预热 10 次并采样 100 次，包含 Node 编解码、进程通信和改写，不含真实 RS 调度、并发排队或上游推理

### 打包

将官方 `cpr-plugin` 放入 PATH，先构建前端。Linux 交叉编译还需要 Zig 和 cargo-zigbuild。以下示例生成 Linux x86_64 安装包

```sh
target=x86_64-unknown-linux-gnu
rustup target add "$target"
cargo zigbuild --manifest-path backend/Cargo.toml --release --locked --target "$target.2.28"
cpr-plugin package --manifest plugin.json \
  --binary "backend/target/$target/release/reasoning-rewrite" \
  --target "$target" --resource-map web=frontend/dist --output-dir dist/v0.1.4
```

Linux ARM64 将 target 改为 `aarch64-unknown-linux-gnu`。Apple 芯片 Mac 使用 `aarch64-apple-darwin` 和 `cargo build --release --locked --manifest-path backend/Cargo.toml --target "$target"`，打包命令相同
