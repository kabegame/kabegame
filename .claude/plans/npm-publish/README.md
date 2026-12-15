# 子仓库的自动发布与发版前的检查

> 目标版本 4.7.2。状态：已实现，未提交（2026-12-12）。npm 发布在各自仓库里做；主仓库不查 npm，只查 tag。真发要等你在子仓库推送，结果写进 `versions/latest/regression.md`「npm 包由子仓库自动发布」。

### 总体设计思路

主程序发版依赖三个子仓库先发好：`@kabegame/plugin-sdk` 与 `@kabegame/types` 两个 npm 包（`kabegame-cli plugin new` 生成的插件依赖它们的同版本 `^<应用版本>`），以及插件仓库 `kabegame/crawler-plugins` 的 Release（安装包里的内置插件从那里来）。以前 npm 包靠手动 `npm publish`，4.7.0、4.7.1 都漏发了，npm 上只到 4.6.0。

改成「**子仓库各自发布，主仓库只看 tag**」。插件仓库已经是这样：推送时 husky 按 `package.json` 的版本打 tag，它自己的流水线据此建 Release。两个 npm 包各加一条流水线：推到 `main` 时，`package.json` 的版本在 npm 上还没有，就先预检（构建、包里的文件齐不齐），再用 npm 的 trusted publishing 发布，发成功了才打 `v<版本>` tag；已经有了就什么都不做。所以 tag 在，就说明这一版发出去了。

主仓库的发版流水线在 gate 里查三个子仓库：主仓库记录的那个提交上要有 tag。两个 npm 包的 tag 还必须正好是 `v<应用版本>`，免得子模块指针停在旧版本、而模板要的是新版本。插件仓库的版本号自成一套（如 `4.7.1.1`），有 tag 就行。任何一个没有，流水线当场失败，不用白跑一个小时的构建。主仓库不查 npm 本身。

认证用 npm 的 trusted publishing（GitHub Actions 的 OIDC）：子仓库里不存 npm token，npm 只认指定仓库、指定 workflow 文件发来的请求，并自动附上来源证明（provenance）。要在 npmjs.com 给两个包各配一次。

### 点 1 — 两个 npm 包自己的发布流水线

- **新增**（两个子仓库各一份，结构相同）
  - `packages/kabegame-types/.github/workflows/publish.yml`
  - `packages/kabegame-plugin-sdk/.github/workflows/publish.yml`

触发：推到 `main`，外加手动（`workflow_dispatch`）。权限 `contents: write`（推 tag）、`id-token: write`（OIDC）。步骤：

| 步 | 做什么 |
|---|---|
| 环境 | Node 24；npm 要 ≥ 11.5.1（trusted publishing 的要求），不够就先升级 npm，并打印版本 |
| 闸门 | 读 `package.json` 的 `name` 与 `version`，`npm view <名字>@<版本>` 已经有 → 补打 tag（没有的话）后结束 |
| 版本 | 版本要比 npm 上的 `latest` 新 |
| 构建 | `types`：把打出的包装进临时项目，用 `plugin new` V8 模板的编译选项编几行用到它的代码，并确认 `Kabegame` 没有退化成 `any`（直接严格检查 `index.d.ts` 过不了，见下）；`plugin-sdk`：`npm install`（`@kabegame/types` 从 npm 装同版本）、`npm run build`、`test-d/smoke.ts` 过类型检查 |
| 包里的文件 | `npm pack` 出 tarball，读它的清单：`exports` / `main` / `types` 指到的每个文件都在；没有 `src/`、`test-d/`、`node_modules`；有 `README.md` |
| 发布 | 把上面那个 tarball 原样 `npm publish`（不带 token，不用写 `--provenance`，trusted publishing 会自动附上）；发完再 `npm view` 一次确认出现了 |
| tag | 打 `v<版本>` 并推送 |

> - `plugin-sdk` 依赖同版本的 `types`：**先推 `types`、等它发完，再推 `plugin-sdk`**。`plugin-sdk` 的流水线从 npm 装 `@kabegame/types@<同版本>`（`--no-save`），顺序错了会在装依赖时失败，不会拿旧的 `types` 编过去。`devDependencies` 里的范围不跟着版本改：两个包是主仓库的 workspace 成员，`deno.lock` 记着这个范围，改了就要每次发版都连带改 `deno.lock`，否则 CI 的 `deno install --frozen` 失败。
> - `package.json` 的 `repository.url` 必须与 GitHub 仓库完全一致（区分大小写），两个包现在都对得上，不要改。
> - 发布用的缓存一律不开（npm 文档的建议）。
> - 失败了推修复提交就会重跑；已经发出去的版本不能再发，要改只能升版本。

> - `@kabegame/types` 现在的内容在 `skipLibCheck: false` 下编不过：只开 ES2022 时缺 `AbortSignal`、`ReadableStream`、`WritableStream`、`Symbol.dispose`，加上 DOM 又和包里自带的 `lib.dom.d.ts` 冲突。插件模板开着 `skipLibCheck`，这些类型在插件里会静默变成 `any`。这是包内容的问题，不在这一期。

### 点 2 — 主仓库发版时查 tag

- **修改**
  - `release.yml` 的 `gate`：在现有检查之后，用 `git ls-tree HEAD` 读三个子模块记录的提交，用 `git ls-remote --tags` 查对应仓库（附注 tag 看带 `^{}` 的那行，同 `build-android.yml`）：
    - `packages/kabegame-types`、`packages/kabegame-plugin-sdk`：`v<应用版本>` 这个 tag 存在，并且指向记录的提交；
    - `src-crawler-plugins`：有 tag 指向记录的提交。
  - 没过就 `::error::` 写清是哪个仓库、记录的是哪个提交、该怎么做，然后让 gate 失败。不拉子模块的内容，整步几秒结束。

### 点 3 — set-version 与记录

- **修改**
  - `scripts/set-version.ts`：跑完后打印接下来要做的事（版本号可以写成 `v<版本>`）：先提交、推送 `types`，等它发完，再提交、推送 `plugin-sdk`；插件仓库照它自己的流程发版；主仓库更新三个子模块的指针。
  - `versions/latest/changelog.md` 开发侧加一条；`versions/latest/regression.md` 加一节。
  - `packages/AGENTS.md` 写明两个 npm 包由各自仓库推到 `main` 时自动发布、主仓库发版时查 tag。
  - 两个子仓库的 `README.md` 各加一小节「发布」。

### 点 4 — 你来做的

- 在 npmjs.com 给两个包各配一个 trusted publisher（见下）。**配好之后两天内必须完成第一次发布，否则这条配置会失效**，所以等子仓库的 workflow 准备好、马上要推的时候再配。
- 子仓库的 workflow 由你在子仓库提交、推送。这一推就会发布 4.7.2：先确认版本提交也在里面，并且先推 `types`。

#### trusted publisher 怎么配

两个包各做一遍：npmjs.com 登录 → Packages → `@kabegame/types`（另一个是 `@kabegame/plugin-sdk`）→ Settings → Trusted publishing → Add trusted publisher → GitHub Actions：

| 字段 | `@kabegame/types` | `@kabegame/plugin-sdk` |
|---|---|---|
| Organization or user | `kabegame` | `kabegame` |
| Repository | `kabegame-types` | `kabegame-plugin-sdk` |
| Workflow filename | `publish.yml`（只写文件名） | `publish.yml` |
| Environment name | 留空 | 留空 |
| Allowed actions | 勾上 `npm publish` | 勾上 `npm publish` |

字段区分大小写，保存时 npm 不校验，填错了要到发布时才报错；配好的不能改，只能删了重建。第一次自动发布成功后，可以在 Settings → Publishing access 选「Require two-factor authentication and disallow tokens」，之后只能经 trusted publishing 发布（不影响它）。

### 以后的发版流程

1. `deno task set-version v<版本>`。
2. `types` 提交、推送 → 它的流水线发 npm、打 tag；发完后 `plugin-sdk` 提交、推送，同样。
3. 插件仓库照它自己的流程发版。
4. 主仓库更新三个子模块的指针并提交，合进 `main`：gate 查三个 tag → 构建 → 打 tag、建 Release → AUR。

### 验收

- gate 的检查抽出来在本机跑：现在（两个子模块记录的是 `v4.7.0` 那个提交）报出两个 npm 包没有 `v4.7.2` tag；插件仓库那一项通过（`v4.7.1.1`）。再造一个指向不对的情况也报出来。
- 子仓库的 workflow：YAML 能解析，脚本过 `bash -n`；闸门、版本、构建、包里的文件这几步用本机的 npm 模拟一遍（不发布）。
- 第一次真发：推 `types` 后 npm 上出现 4.7.2 并带 provenance、仓库多了 `v4.7.2` tag；再推一次（版本没变）流水线在闸门处结束。
