# CI 接入指南 (V0.1)

本仓 GitHub Actions CI 由 `feature/gm-console-v0.1` merge 进 dev 后
落地。**目前是六份 workflow**（`[FACT]` 2026-10-24 核验 `.github/workflows/` 目录）:

- **`gm-console.yml`** — 网页版 CI (typecheck / lint / test / build)
- **`rust-backend.yml`** — Rust 后端 CI (fmt / clippy / test / release build / audit)
- **`gm-desktop.yml`** — 桌面端 CI (`build` = lint / svelte-check / test / build / cargo check;
  `msi` = Windows 上真实 release 打包并校验产物)
- **`gm-desktop-bundle.yml`** — 桌面端跨平台打包 CI (`dmg` = macOS / `deb` = Linux /
  `appimage` = Linux / `deb-install` = **裸机容器里真装一次**)，产物必须通过结构校验
  才算通过。详见「跨平台打包 CI」与「`.deb` 裸机安装 job」两节
- **`frontend-audit.yml`** — **前端依赖告警门禁**(`pnpm audit --json` 的棘轮),
  见「前端依赖告警门禁」一节
- **`release.yml`** — **仅由打 `v*` tag（或 `workflow_dispatch`）触发**，产出
  `draft: true` 的草稿 release。发布与否是人的决定，不是这个 workflow 的决定。

> 下方「当前状态」一节记录的是 **2026-10-02 时点**的状态，当时只有前两份 workflow，
> 且两者各 4 次 run 全红。该历史记录保留原样，未随本文修订而改写；
> 其后的实测结论见「修复后状态」及更晚 commit 的报告。

> `[FACT]` 注意用词：**workflow 文件"落地"了，但 CI 并没有"就位"。**
> 落地的是 YAML 定义；实际门禁一次都没跑通（8 次 run 全红）。
> 详见下方「当前状态」。

## 当前状态（2026-10-02 核验）

> `[FACT]` **自引入以来，两个 workflow 每一次跑都是红的。**
> 仓内可查的 GitHub Actions run 共 **8 次，8 次全红**，时间跨度 **2026-09-20 → 2026-09-26**
> （`gm-console` 4 次 / `rust-backend` 4 次），**无一条 green 记录**。

| workflow | run 数 | 结论 | 时间范围 | 首个失败 step | 该 step 之后被 skip 的实质 gate |
| --- | --- | --- | --- | --- | --- |
| `rust-backend` | 4 | 4 红 | 2026-09-20 → 2026-09-25 | step 5 `Check formatting` | 6 Clippy / 7 unit tests / 8 doc tests / 9 release build |
| `gm-console` | 4 | 4 红 | 2026-09-20 → 2026-09-26 | step 3 `Set up Node.js` | 4 Install pnpm / 5 deps / 6 typecheck / 7 lint / 8 unit tests / 9 coverage gate / 10 format check / 11 build |

**关键含义**：两个 workflow 都在 **setup 阶段**就红，其后的实质 gate **一次都没有执行过**。
所以以下内容**目前都不是 CI 验证过的**：

- `[FACT]` Rust 侧 —— clippy、unit tests（`cargo test --bins`）、doc tests、release build
- `[FACT]` 前端侧 —— typecheck、lint、unit tests、coverage gate、format check、build

> 换言之：**本仓当前没有任何一道实质 CI 门禁真正跑通过。**
> 任何"CI 绿了所以代码 OK"的推论在现状下都不成立。

### 失败根因（已核验）

**根因 1 —— `rust-backend.yml`：`rustfmt` 这道门从未在代码库上跑过**

- `[FACT]` step 5 `cargo fmt --all -- --check` 报出**仓库级 diff**，直接判红。
- `[INFERENCE]` 这是该 gate 首次真正作用于代码库，代码库从未按 `rustfmt` 全量格式化过，
  因此第一次跑必然红 —— 属于**首次执行暴露的存量问题**，不是回归。
- 连带后果：step 6–9 全部 `skipped`。

**根因 2 —— `gm-console.yml`：`cache: 'pnpm'` 声明在 pnpm 安装之前，且 lock 文件路径不存在**

- `[FACT]` step 3 `Set up Node.js` 报 `Unable to locate executable file: pnpm`。
- `[FACT]` step 3 的 `actions/setup-node@v4` 带了 `cache: 'pnpm'`，它需要能调用 `pnpm`
  才能计算缓存目录；但 pnpm 是在 **step 4 `pnpm/action-setup@v4`** 才安装的 —— **顺序反了**。
- `[FACT]` step 3 还指定了 `cache-dependency-path: apps/gm-console/pnpm-lock.yaml`，
  而**该文件不存在**。`git ls-files` 核验：仓内被 track 的唯一 lock 文件是
  `apps/gm-desktop/pnpm-lock.yaml`，`apps/gm-console/` 下**没有任何** lock 文件。
- 连带后果：step 4–11 全部 `skipped`。

### 修复后状态：`[FACT]` 已转绿（2026-10-02 实测）

> `[FACT]` 上方两个根因均已修复并合入 `dev`，**两个 workflow 在 `dev` 上首次全绿**。

| workflow | run ID | 结论 | 实质 gate 执行情况 |
| --- | --- | --- | --- |
| `rust-backend` | `36958860879` | **success** | 5 fmt / 6 clippy `-D warnings` / 7 unit tests / 8 doc tests / 9 release build —— **全部 success** |
| `gm-console` | `36958860895` | **success** | 6 typecheck / 7 lint / 8 unit tests / 9 **coverage gate** / 10 format check / 11 build —— **全部 success** |

两次 run 均基于 `dev` @ `a34d812`。

**这是本仓 CI 历史上的第一次全绿**（此前 8/8 全红）。上表列出的每一个「该 step 之后
被 skip 的实质 gate」，**现在都已经在 CI 上真实执行并通过**。历史遗留的未验证状态到此结束。

修复内容摘要（详见各 commit）：

- `[FACT]` `rust-backend`：全仓 `cargo fmt`；修复 8 个 clippy error（6× `result_large_err`、
  1× `map_identity`、1× `unused_variables`）；新增 `rust-toolchain.toml` 钉到 1.98.1，
  消除 `stable` 漂移导致绿门禁再次变红的隐患。
- `[FACT]` 修复一个真实缺陷：`src/server/http.rs` 用 `.merge(api)` 把 REST 路由挂在
  **根路径**，与 Git 协议的 `/repos/*key` 兜底路由冲突，axum 0.7 在构造期直接 panic，
  导致 23 个测试失败。改为 `.nest("/api", api)` —— 这与 `scripts/regression-it.ps1`
  （47 条断言打 `/api/*`）、`scripts/smoke.ps1`（Git 协议走根路径）以及
  `apps/gm-console/src/api/client.ts`（`baseURL: '/api'`）三方既有契约一致。
- `[FACT]` `gm-console`：补齐并提交 `apps/gm-console/pnpm-lock.yaml`（此前不存在，
  `--frozen-lockfile` 无法满足）；把 `pnpm/action-setup` 移到 `setup-node` **之前**；
  CI Node 版本 20 → 22（Node 20 "Iron" 已于 2026-04-30 EOL，
  且 `@testing-library/jest-dom@6.x` 声明 `engines.node: ">=22"`）。
- `[FACT]` 覆盖率门禁：`vite.config.ts` 的 70% 阈值**未被下调**。补测试把实测覆盖率
  从 **6.22% / functions 29.16% / branches 54.87%** 提升到
  **73.11% / 85.04% / 89.12%**，测试数 24 → 173，阈值原样通过。

### 第三条 workflow：`gm-desktop` 已纳入 CI（2026-10-02）

> `[FACT]` `apps/gm-desktop/`（Tauri 2 + Svelte 5 桌面端）此前**不在任何 workflow 的
> `paths` 触发范围内** —— 桌面端改坏了 CI 不会响。该缺口正是上一节那个生产构建
> 缺陷被长期掩盖的原因。

**`.github/workflows/gm-desktop.yml` 首次运行即全绿**：run `36975561146` → `success`
（基于 `dev` @ `f784ffd`），13 个 step 全部 `success`：

| step | 结果 | 覆盖内容 |
| --- | --- | --- |
| 3–5 | success | pnpm 先于 `setup-node`（Node 22）、`--frozen-lockfile` |
| 6 Lint | success | ESLint，此前因 devDependencies 缺 eslint 从未执行过 |
| 7 Svelte check | success | `svelte-check` 0 errors |
| 8 Unit tests | success | vitest 63 passed |
| 9 Build | success | Vite 生产构建，产出 dist（此前**无法构建**） |
| 10–11 | success | Rust 1.98.1 toolchain + Tauri 2 的 Linux 前置依赖（WebKitGTK/GTK） |
| 12 Cargo check | success | `src-tauri` 的 Rust 侧编译，此前完全无任何 workflow 覆盖 |

`[FACT]` 门禁范围刻意保持**轻量**：不做完整 `tauri build` / `.msi` / `tauri-action`，
那需要完整打包工具链与多 OS matrix。见下方「已知限制」第 2 条。

## 跨平台打包 CI：`gm-desktop-bundle.yml`（2026-10-05）

> `[FACT]` `apps/gm-desktop/src-tauri/tauri.conf.json` 声明
> `"targets": ["msi", "dmg", "appimage", "deb"]`，但在本文修订之前，CI **只构建过
> `msi`**。`dmg` / `appimage` / `deb` 从未被任何一次 run 产出过 —— 也就是说
> 配置文件在断言三个从未被验证的平台。

`gm-desktop-bundle.yml` 补上这三个平台，每个平台一个 job，互不依赖
（`[FACT]` 没有任何 `needs:`，与 msi lane 的理由一致：一个 gate 变红不得掩盖另一个）。

### 现在构建什么

| 平台 | target | runner | 结构校验（判定"产物为真"的依据） | 签名 |
| --- | --- | --- | --- | --- |
| macOS | `dmg` | `macos-latest` | `hdiutil imageinfo` 解析镜像 → `hdiutil attach -readonly -nobrowse` **只读挂载** → 断言 `.app` 内 `Contents/MacOS/gm-desktop` ≥ 1 MiB、`Info.plist` 含 manifest 版本 → **并从挂载卷里真的启动该应用**，断言 webview 报告了「UI 已挂载」（见下节） | `[FACT]` **未签名**。`APPLE_SIGNING_IDENTITY=-` 仅为 ad-hoc 签名；**未公证**（notarization 需要 Apple ID / App Store Connect key，本项目没有） |
| Linux | `deb` | `ubuntu-latest` | `dpkg-deb --info` 解析 control 字段、`Version:` 必须等于 `tauri.conf.json` → `--contents` 必须含 `usr/bin/gm-desktop` ≥ 1 MiB 与 `.desktop` 条目 | `[FACT]` 不需要签名，也没有任何签名 |
| Linux | `appimage` | `ubuntu-latest` | 前 4 字节必须是 ELF magic `\x7fELF` + `file(1)` 必须是 64 位 ELF 可执行 + 5 MiB 体积下限 | `[FACT]` 不需要签名 |
| Linux | `deb`（第二道） | `ubuntu:24.04` **容器** | **真机安装**：见下节 | `[FACT]` 不需要签名 |

`[FACT]` 三者的体积下限与"内嵌二进制 ≥ 1 MiB"下限，量级依据是
`docs/reports/2026-10-05-bundle-ci/README.md` 实测的 MSI 内嵌可执行文件 19,577,344 B；
下限取 1–5 MiB，只为区分"真包"与"空包/改名包"，不会成为真包变红的原因。

`[FACT]` 每个 upload 都是 `if-no-files-found: error`（失败诊断用的那一个除外，它是
`if: failure()` + `ignore`，与 msi job 同一处理），理由沿用 msi job 已写明的：
默认 `warn` 会让一个什么都没产出的 job **保持绿色**。

`[FACT]` artifact 名字里的版本来自 verify 步骤写出的 `manifest.json`（workflow 里
`jq -r .version`），不是写死的字符串；`manifest.json` 写完会**重新读回**并与磁盘上的
文件逐项比对 size/sha256，与 `verify-msi.ps1` 对 `msi-out/manifest.json` 的处理一致。

## `.deb` 裸机安装 job：`deb installs and links on a stock Ubuntu`（2026-10-07）

`[FACT]` run `37553686524` 首次运行即通过，实测输出：

```
Setting up gitgit-desktop (0.1.0) ...
    ok  gitgit-desktop -> /usr/bin/gm-desktop (31995040 B)
    ok  127 libraries resolved
    ok  /usr/share/applications/gitgit Desktop.desktop
```

### 为什么容器是承重结构，不是附带配置

`[FACT]` `deb` **构建** job 在 `ubuntu-latest` 上装 `libwebkit2gtk-4.1-dev` 等开发
依赖。一个缺依赖的 `.deb` 在那台机器上照样装得上——依赖已经在那里了。
`ubuntu:24.04` 什么都没有，这才是「用户真正拥有的那种机器」。
所以拿掉 `container:` 是让本 job 静默退化成演出的最可能方式，而门禁把这件事定义为
**失败**而非风格建议。

### 本 job 首推时整组断言一条都没执行

`[FACT]` 首推（run `37551742758`）失败信息：

```
/__w/_temp/1b0f7435-....sh: 1: set: Illegal option -o pipefail
##[error]Process completed with exit code 2.
```

`[FACT]` 带 `container:` 的 job，每个 `run:` step 跑在 `/bin/sh`（ubuntu:24.04 上是
dash），而不是 hosted Ubuntu 默认的 bash。`set -o pipefail` 不是 POSIX；最后一个 step
还用了 `<(...)` 进程替换，dash 连语法都没有。**同一份 YAML 去掉 `container:` 就会跑
bash**，step 内容一个字都不用改，所以 step 本身没有任何东西会提示这个变化。

`[FACT]` 误导性更强的一点：GitHub 把失败归给 `apt-get install` 那一步，而包根本没被
碰过。本 job 存在的每一条断言——`dpkg-query` 状态、`ldd` 解析、`desktop-file-validate`——
在那一刻都仍未被证明。

`[FACT]` 修复是 job 级 `defaults.run.shell: bash`（不是逐步骤写），这样日后新增的
step 继承 bash 而不是静默退回 dash。

### 门禁

`tests/unit/deb-install-gate.test.ts`，14 例。其中一组是**全仓**不变式：
按 runner 的真实优先级（step `shell:` > job `defaults.run.shell` > workflow
`defaults.run.shell` > 平台默认）解析每个 `run:` step 的实际 shell，bash-only 语法
不得落在解析为 `sh` / `pwsh` 的 step 上。

三个变异，各自单独跑完整 470 例：

| 变异 | 结果 |
| --- | --- |
| 删掉 `deb-install` 的 `defaults.run.shell: bash` | 2 红 / 468 绿 |
| **新增**一个无关 workflow 里的 container job（`deb-install` 保持正确） | 2 红 / 468 绿，指向新文件 |
| 该 container job 保留，但把 bash-only 语法写进注释 | 1 红 / 469 绿 |

第二个变异是证明它是全仓不变式、而不是照着出 bug 的那个 job 拟合出来的。
第三个证明注释里提到 `set -o pipefail` 不等于代码用了它。

### 刻意不验证的部分

`[UNVERIFIED-FACT]` **GUI 从未被观测运行过。** 本 job 不启动窗口：webkit/GTK 应用在
无 dbus、无 seat、无硬件的容器里启动失败的原因与打包无关，而会因这些原因变红的门禁
最终只会被关掉。已证明的是打包能控制的部分：包在一台什么都没有的机器上装得上、
依赖表足以**链接**二进制、启动元数据格式正确。该边界写在 job 内并由门禁强制，
防止它日后悄悄漂进文档。

### 已由实跑定论的部分（2026-10-05 首跑，2026-10-07 全部绿灯）

> ~~`[UNVERIFIED-FACT]` **这份 workflow 一次都没有跑过。**~~
> **已过时。** run `37551742758` / `37553686524` 已四次构建并校验通过，
> `dmg` / `deb` / `appimage` / `deb installs and links` 全部 `success`。
> 下表逐条给出当时的判定。

首次 run 的待定清单及其**实际结果**：

| 待定项 | 实际结果 |
| --- | --- |
| 1. AppImage 构建时的联网下载 | `[FACT]` **通过。** `AppRun-{arch}`、linuxdeploy `07333c6`、可选 plugin 三项下载均未阻断构建 |
| 2. `.dmg` 的 `bundle_dmg.sh` 在 headless runner 上 | `[FACT]` **通过。** `--skip-jenkins` 分支足够，未触发 `TAURI_BUNDLER_DMG_IGNORE_CI` |
| 3. `hdiutil attach` 能否在 runner 上成功 | `[FACT]` **通过。** 只读挂载成功，`.app` 内二进制 ≥ 1 MiB 断言成立 |
| 4. `macos-latest` 的架构 | `[FACT]` 按预期不确定；校验脚本刻意不断言 arch 段，实测产出 `aarch64` |
| 5. `src-tauri/Cargo.lock` 陈旧 | `[FACT]` **不成立**——实测已推翻，见下 |

`[FACT]` 第 5 条同样被推翻了。原文称「`src-tauri/Cargo.lock` 仍然是陈旧的」，
并据此推断「`tauri build` 不带 `--locked`，会在 runner 上重新解析并改写 lock，
因此产物不是从已提交的 lock 构建的」。

2026-10-07 在 `apps/gm-desktop/src-tauri/` 实测：

```
cargo metadata --locked --format-version 1
→ exit 0，解析出完整依赖图（3,405,069 B 的 metadata）
→ Cargo.lock 的 SHA-256 前后一致
```

`--locked` 的语义是「断言 `Cargo.lock` 不会发生改变」——若 lock 与 manifest 不一致
或缺项，cargo 直接报错退出。它以 0 退出并解析出整张图，且 lock 逐字节未变，说明
lock 与 `Cargo.toml`（含 `gitgit = { path = "../../.." }` 的按路径依赖）是自洽且完整的。

因此「产物不是从已提交的 lock 构建的」这一推论不成立：cargo 在 lock 自洽时按 lock
构建，并不会「重新解析」。`[INFERENCE]` 仍然成立的那一小部分：`tauri build` 确实
没有显式传 `--locked`，所以这个性质目前是**成立的**而非被**保证的**——它依赖
「lock 恰好是自洽的」这一事实，而不是被门禁钉住。要把它变成保证，需要在打包
路径上让 cargo 收到 `--locked`。

### `.deb` 的 `Depends:` 字段 —— 此前记述已双重过时

> ~~**已知问题：`.deb` 不会有 `Depends:` 字段**~~
> **已过时。** 本节原有五条论断全部作废，保留在此是因为「过时记述比没有记述更糟」——
> 它会让读者以为这条路径无人看管。

- ~~`[FACT]` `tauri.conf.json` 中 `bundle.linux.deb.depends` 是 `[]`。~~
  → `[FACT]` 自 2026-10-05 起声明了 `libwebkit2gtk-4.1-0` 与 `libgtk-3-0`。
- ~~`[INFERENCE]` 产出的 `.deb` 不会声明任何依赖，装到干净机器上大概率起不来。~~
  → `[FACT]` **已被推翻**，见下面的实测。
- ~~`[FACT]` `verify-bundle.sh` 检出这一点后只打印 NOTE 不判红。~~
  → `[FACT]` 2026-10-05 起升级为 `die`（硬失败）：列表为空、或声明的依赖没写进
  控制文件，都会让 job 变红。

`[FACT]` **外部验证**（run `37553686524`，2026-10-07）：`ubuntu:24.04` 裸机上
`apt-get install ./pkg/*.deb` 为这份依赖声明拉入 **222 个包**（131 MB），随后
`ldd` 报告 **127 个共享库全部解析成功**，无一条 `=> not found`。也就是说
`[INFERENCE]` 那一行担心的「装到干净机器上起不来」，实测没有发生。

## 前端依赖告警门禁：`frontend-audit.yml`（2026-10-24）

> `[FACT]` **前端此前完全没有依赖告警门禁。** Rust 侧自 2026-10-05 起有
> `cargo audit`（`rust-backend.yml` 的 `audit` job），而两个前端的
> `pnpm audit` 从未在任何 workflow 里跑过。实测 2026-10-24：
> `apps/gm-console` 累积了 **17 条**告警（其中 3 条 critical），
> `apps/gm-desktop` 累积了 **9 条** —— 没有任何一道 CI 门禁会报告它们。

### 为什么是棘轮而不是硬门禁

`pnpm audit` 今天就是非零退出（`gm-console` 仍有 15 条，全部在 devDependency 链上），
硬门禁第一次跑必红，然后就会被人关掉 —— 这不是假设：Rust 侧的 UT 计数契约就因为
同样的原因**空转了 19 天**。所以这道门禁只在**出现新告警**时失败，而把「已消失的
告警」当作信息报出。

> `[FACT]` 棘轮判定的三种结果:
> - **new** —— 告警在 audit 输出里、不在基线里。**失败**，并点名。
> - **resolved** —— 在基线里、已不在 audit 输出里。**信息**，不失败。
> - **fabricated** —— 在基线里，但 npm 告警库里查不到。**失败**，并点名。

### 基线是「已知情况的记录」，不是 ignore 清单

`scripts/frontend-advisory-baseline.json` 里每一条都带 GHSA id、包名、实测版本与
修复区间，checker **每次运行都拿 npm 告警库逐条复核**：查不到的就判 fabricated
并失败。这正是它不能被当成 suppress 机制的原因 —— 仓内**没有** `pnpm audit --ignore`，
**没有** waiver 清单，也**没有**任何把漏洞版本钉死的 `pnpm.overrides`。

> `[FACT]` 判据是**解析 JSON**，不是 grep 文本。一个「只要 advisory id 出现在注释里
> 就能通过」的门禁不是门禁，而本仓恰好被这类东西咬过。

### 变异证明

| 变异 | 期望 | 实测 |
| --- | --- | --- |
| 基线里加一条编造的 advisory | 失败并点名 | `exit 1`，`baseline entry GHSA-4vj9-q7rp-3m8x (postcss-selector-parser 6.1.4) is not a real advisory` |
| 基线里删掉一条真实 advisory | 失败并点名 | `exit 1`，`new advisory GHSA-9jrq-w75r-8gcw (vite) :: not in the baseline` |
| 还原 | 绿 | `exit 0`，`passed=41 failed=0` |

> `[FACT]` 还原后基线文件与变异前的字节完全一致（SHA-256 相同），仓内没有留下任何
> 编造条目。

### 依赖与失败模式

> `[FACT]` 这道门禁**不装依赖**：`pnpm audit` 读的是已提交的 `pnpm-lock.yaml`，不是
> `node_modules`。实测 2026-10-24：在一个只放 `package.json` 与 `pnpm-lock.yaml`
> 的目录里跑 audit，报出的告警与完整安装后一致。
> `[FACT]` 唯一的外部依赖是 **npm registry**：`pnpm audit` 查它，checker 再查它一次
> 以复核基线。registry 不可达时 checker **失败退出（exit 2）**而不是通过 ——
> 「因为什么都没检查到而通过」比没有门禁更糟。

## 打包产物启动证明：`msi-launch`（2026-10-25）

`[FACT]` **Windows 打包产物现在会被真的启动。** 新 job `msi-launch`
（`.github/workflows/gm-desktop.yml`）装好 `msi` job 产出的**打包后**的包、启动它、
断言弹出**顶层窗口**，然后停掉进程并卸载。实测 2026-10-25：

```
ok  installed executable: C:\Program Files\gitgit Desktop\gm-desktop.exe (19164160 B)
==> started 'C:\Program Files\gitgit Desktop\gm-desktop.exe' (pid 7552); waiting for a window
ok  the application is running with a window: 'gitgit Desktop'
--  stopping pid 7552
ok  uninstalled
ok  PASS: the packaged application installed, started, presented a window, and was removed
```

`[FACT]` **它与 `msi-install` 分开，是有意的。** `msi-install` 的契约是
「四个变体逐个装、断言、卸干净」，**不启动应用**；理由是 **Linux** 容器里
webkit 应用起不来（无 dbus、无 seat），那是与打包无关的失败，这类门禁最终只会被关掉。
而 `windows-latest` 有真实桌面、镜像里带 Edge WebView2，所以同一个问题在 Windows
上可以问——而且问的是**打包后的产物**，比此前所有关于产物的断言（字节对不对、位置
对不对、包装不装得上）都强一档：装得上却在启动时崩掉的包，此前会满足每一道检查。

`[FACT]` **判据是窗口出现，不是进程起来。** 进程可能起一秒就死，窗口也可能创建了
却不显示；`MainWindowHandle` 非零才说明进程拥有一个顶层窗口，标题也一并检查。

`[FACT]` **setup 问题一律判失败。** 缺包、找不到可执行名、缺 `msiexec` 都是非零
退出——「因为什么都没检查到而通过」比没有门禁更糟。

> `[FACT]` **可执行文件名带扩展名。** `Get-ChildItem -Filter` 匹配**整个文件名**，
> `-Filter 'gm-desktop'` 匹配不到 `gm-desktop.exe`。本 job 第一次 CI 运行就栽在
> 这里：装成功了、文件就在 Program Files、脚本却说「没找到」——应用一次都没被启动。
> 现在文件名从 crate 名派生一次（`"$ExeName.exe"`），文件搜索与进程名都从同一个变量取。

## 窗口像素断言：窗口不是一块白板（2026-11-04）

`[FACT]` **`msi-launch` 现在断言窗口里的**像素**，不只是窗口存在。**
「窗口句柄非零 + webview 启动标记」这两条，白页 + 标题栏、启动闪屏、
报错页、Windows 崩溃对话框**全都满足**——而这四种恰恰是这道 job 要抓的失败。

`[FACT]` **判据是产品特有的，不是「不是纯色」。** 两条，必须同时成立：

1. **路由内容区**里必须有产品自己的**强调色**像素。强调色不是写死的，而是从产品自己的
   `tailwind.config.js` 里读出来的（`#22c55e` / `#16a34a` / `#15803d`），
   所以判据不会和实际发布的调色板脱节。
2. 捕获里必须有**多于一个色块**（每通道 4 bit 量化后 ≥ 12 块），
   所以「一整片品牌色」的闪屏也过不了。

> `[FACT]` **强调色只在「路由内容区」里数，这是第二遍修的地方。**
> 应用本身是**外壳 + 路由内容区**：左边 `w-56`（224px）的侧边栏、上面 `h-12`（48px）
> 的状态栏，路由内容渲染在它们的右边和下边。**外壳自己就画强调色**——侧边栏里选中的
> 主题/语言开关是 `bg-accent-500`，状态栏的主按钮也是。所以**按整窗数强调色，
> 一个报错页也能过这道判据**。
>
> 实测 2026-11-05（开发机，抓的是跑起来的真应用）：整窗 **6753** 个强调色像素，
> 其中侧边栏 2225、状态栏 2264 —— **光外壳就有 4489 个**，是 150 门限的 29 倍。
> 路由内容区里是 2264 个；把路由内容换成报错卡片后是 **0** 个。
>
> 所以外壳的尺寸也从**产品自己的组件**里读出来（`Sidebar.svelte` 的 `w-56`、
> `ServerStatusBar.svelte` 的 `h-12`），布局改了也不会悄悄量错区域。

> `[FACT]` **只取饱和的那几档强调色。** 实测 2026-11-04：Windows 11 标题栏画的是
> `#F3F3FF`，而产品最浅的一档强调色 `#f0fdf4` 距它每通道 ≤ 12 —— 一个完全没有产品的
> 空窗口也能匹配上（实测匹配 39713 像素）。`#22c55e` / `#16a34a` / `#15803d` 在
> 同一张空窗口上的匹配数是 0。

实测（**runner**：`windows-latest`，2026-11-05 UTC，打包后的 `.msi` 装出来的那一份）：

| 捕获方式 | 尺寸 | 不同颜色数 | 色块数 | 强调色像素 |
| --- | --- | --- | --- | --- |
| `PrintWindow(PW_CLIENTONLY\|PW_RENDERFULLCONTENT)` | 1044x788 | 2835 | 773 | **8010** |
| `PrintWindow(PW_RENDERFULLCONTENT)` | 1044x788 | 2965 | — | 8010 |
| `PrintWindow(PW_CLIENTONLY)` | 1044x788 | 2 | — | 0 |
| `PrintWindow(0)` | 1044x788 | 497 | — | 0 |
| **故意空白窗口（负对照）** | 1280x800 | **2** | **2** | **0** |

同一套判据在开发机（Windows 11，2026-11-04，打包后的 release 二进制）上的数：

| 捕获方式 | 尺寸 | 不同颜色数 | 色块数 | 强调色像素 |
| --- | --- | --- | --- | --- |
| `PrintWindow(PW_CLIENTONLY\|PW_RENDERFULLCONTENT)` | 1296x839 | 620 | 173 | 6753 |
| `PrintWindow(PW_RENDERFULLCONTENT)` | 1296x839 | 752 | 203 | 6753 |
| `PrintWindow(PW_CLIENTONLY)` | 1296x839 | 2 | 2 | 0 |
| `PrintWindow(0)` | 1296x839 | 372 | 111 | 0 |
| **故意空白窗口（负对照）** | 1280x800 | **2** | **2** | **0** |

`[FACT]` **门限：路由内容区里强调色 ≥ 150 像素、整窗色块 ≥ 12。**
runner 上（整窗口径）实测 8010 / 773，分别是门限的 53 倍与 64 倍；空白对照是 0 / 2，两条都不过。

`[FACT]` **修前 / 修后（开发机实测，2026-11-05，抓的是跑起来的真应用）。
判据改的是「强调色在哪一块数」，所以同一个捕获两种口径的数是：**

| 捕获 | 整窗强调色 | 路由内容区强调色 | 修前判定 | 修后判定 |
| --- | --- | --- | --- | --- |
| 真的产品（首页） | 6753 | **2264** | 通过 | **通过** |
| 真的报错页（把路由内容换成报错卡片） | **4489** | **0** | **通过**（缺陷） | **拒绝** |
| 故意空白窗口（负对照） | 0 | 0 | 拒绝 | 拒绝 |

> `[FACT]` 中间那行就是缺陷本身：**整窗口径下报错页有 4489 个强调色像素**（全是外壳画的），
> 轻松越过 150 的门限，所以旧判据会把报错页当成产品放过去。路由内容区口径下是 0，拒绝。
> 真产品的路由内容区里有 2264 个（首页那个 `btn-primary` 的开始/停止按钮），
> 是门限的 15 倍。

`[FACT]` **`PW_CLIENTONLY` 单独用抓不到 webview。** WebView2 走 DirectComposition，
只有 DWM 路径（`PW_RENDERFULLCONTENT`）才问合成器要屏幕上的内容。
所以四种策略按「DWM 优先」排序逐个试，取**路由内容区里**强调色像素最多的那一帧。
（runner 与开发机上都是 `PW_CLIENTONLY` 抓成 2 色、0 强调色像素。）

`[FACT]` **job 自己带负对照。** 每次跑 `msi-launch` 都会先用**同一条捕获路径**
抓一张**故意空白**的窗口（一个没有内容的顶层窗口），并断言同一套判据**拒绝**它；
拒绝不了，这道 job 直接判失败。所以「这条判据能变红」不是承诺，是每次运行都在做的事实。
runner 上 2026-11-05 实测：负对照 `0 accent pixels, 2 distinct colours, 2 colour regions, 1280x800`
→ 被拒绝；应用窗口 `8010 accent pixels, 2835 distinct colours, 773 colour regions, 1044x788`
→ 通过。

`[FACT]` **整条脚本的红路径也实测过。** 把判据临时指向一个产品并不使用的颜色
（`tailwind.config.js` 的强调色临时改成 `#ff00ff`，随后还原），
`verify-msi-launch.ps1` 退出码 1，并打印：
「expected: at least 150 pixels of the product's accent colour and at least 12 colour regions.
measured: 0 accent pixels, 620 distinct colours, 173 colour regions, 1296x839.
The capture is at '…/window.png'」——门限、数值与截图路径都在。

`[FACT]` **判据本身每个 PR 都被测一次。** 决定逻辑放在
`apps/gm-desktop/scripts/window-capture.ps1`（无副作用），由
`apps/gm-desktop/scripts/test-window-capture.ps1` 用合成捕获驱动，
而 `gate` workflow（每个 PR 都跑）执行它。合成用例覆盖四种必须被拒绝的失败：
纯白页面、整片品牌色的闪屏、纯白页面 + 原生标题栏、报错页。

`[FACT]` **两张 PNG 会作为 artefact 留下。** `msi-launch-evidence/window.png`
（应用窗口）与 `msi-launch-evidence/blank-control.png`（空白对照），
由 `actions/upload-artifact@v4` 上传，保留 7 天。判红时第一张就是
「窗口到底显示了什么」的答案。
## 打包产物启动证明：macOS `.dmg`（2026-11-05）

`[FACT]` **macOS 的打包产物现在会被真的启动。** `gm-desktop-bundle.yml` 的 `dmg`
job（**不是新 job** —— 那个名字是被分支保护钉住的 required context
`dmg (unsigned, ad-hoc app)`，改名会让 PR 永远 pending）把 `.dmg` **只读挂载**，
从**挂载卷里**启动应用本体，并断言 webview 报告了「UI 已挂载」。

判定与 Windows lane 同源：webview 报告挂载成功时，应用往**自己的日志文件**写
一行 `GITGIT_UI_BOOT_MARKER_V1`，而这行**带本次启动的一次性 token**（环境变量
`GITGIT_UI_BOOT_NONCE`，由启动器铸造后交给它启动的子进程）。**判定逻辑没有第二份
实现**：`verify-dmg-launch.ps1` 直接 dot-source `msi-launch-log.ps1`（文件名里的
`msi` 是历史名，逻辑本身与平台无关），两个平台因此不会在「什么算证据」这件事上
漂移。日志目录也不是写死的：`tauri.conf.json` 的 `identifier` 读出来，macOS 上
Tauri 的 `app_log_dir()` 是 `~/Library/Logs/<identifier>`。

`[FACT]` **实测**（run `42032236510`，`dmg (unsigned, ad-hoc app)` 全绿）：

```
==> launch proof for gitgit Desktop_0.1.0_aarch64.dmg (binary 'gm-desktop', identifier 'com.gitgit.desktop')
    ok  mounted read-only at /var/folders/.../volume
    ok  application bundle: /var/folders/.../volume/gitgit Desktop.app
    webview-boot marker: GITGIT_UI_BOOT_MARKER_V1 7e5dc073954940659cb54ddea5ce797e
==> starting '.../volume/gitgit Desktop.app/Contents/MacOS/gm-desktop'; waiting for the webview-boot marker
    started (pid 22816)
    ok  the webview reported that the UI booted: '/Users/runner/Library/Logs/com.gitgit.desktop/gitgit Desktop.log'
    ok  log directory: /Users/runner/Library/Logs/com.gitgit.desktop
```

`[FACT]` **红路径是证明的一部分，不是可选项。** 同一个 job 里另有一个 step：它
**不启动应用**地跑一遍证明，并**要求它失败** —— 唯一能写下这枚 token 的进程从未
启动，那行标记就不可能出现，证明必须变红。「因为什么都没检查到而通过」比没有门禁
更糟，所以这个 step 明确要求非零退出码，而不是接受一个跳过。

> `[FACT]` 第一轮 CI run（`42030461126`）里这个 step 自己红了（exit 1），而**原始
> 日志里没有留下任何错误记录** —— 证明的输出与 GitHub 的
> `Process completed with exit code 1` 之间什么都没有。那一步里唯一的非零退出码是
> 子进程的，而它**本来就该是 1**（红路径要求证明失败）。宿主 PowerShell 会不会把
> 子进程的退出码传播成会话退出码，是 runner 上 PowerShell 版本的属性，不是本仓的
> 属性 —— 所以这个 step 自带显式 `exit 0`，并在开头关掉
> `$PSNativeCommandUseErrorActionPreference`（仓库自己的 PowerShell 脚本也是这么
> 做的：否则子进程的非零退出码会在读到它之前就变成一个终止性错误）。

`[FACT]` **它没有证明窗口看起来对。** macOS 没有 `PrintWindow`，Windows lane 的
像素判据（`window-capture.ps1`）不在本 lane 范围内；本 lane 证明的是「应用启动了，
并把产品渲染进了 webview」，不是「界面正确」。它不替代视觉回归测试。

`[FACT]` **Linux 容器那一侧没有变。** `deb-install` 依旧刻意不启动窗口：webkit/GTK
应用在无 dbus、无 seat、无硬件加速的容器里启动失败的原因与打包无关，而这类会误红
的门禁最终只会被关掉。

## 云盘端到端门禁：`cloud-e2e`（2026-11-24）

`.github/workflows/rust-backend.yml` 的 `cloud end-to-end against this repository's own object store`
这一个 step 跑 `scripts/verify-cloud-e2e.ps1`：它启动本仓自己的 `gitgit-objectstore` 二进制
（随机端口、每次现铸的一次性 secret、只走环境变量），用真 git 建一个真的裸仓库（真提交、
真 blob、真 ref），然后把 `gitgit cloud` 这个**二进制**从头到尾走一遍。

> `[FACT]` 库层本来就有端到端测试（`src/cloud/backup.rs` 直连真的 S3 兼容端点），但
> `gitgit cloud` **二进制**从未被端到端跑过 —— 每个 `gitgit key *` 子命令里的
> `Handle::current().block_on` panic 就是这么躲过去的。

### 这道门禁证明了什么

`[FACT]` 2026-11-25 实测，**86 条断言全绿**（`exit 0`）。覆盖的是：连接磁盘（凭据只走
环境变量）、列出磁盘、用真仓库备份、**真损坏**（HEAD 指向不存在的分支、分支 ref 被删、
留下标记文件、一个普通文件的内容被改掉）、列出快照、还原、**撤销还原**、断开并重连后快照
仍在远端。

`[FACT]` 2026-11-24 补上了**安全快照**这一段（ADR-0025 §2.4）：

- 还原把仓库换回去时，**它替换掉的那份状态被留成一张安全快照**，并且 CLI 把它的 key 打
  出来 —— 那是用户的退路；
- 把那张安全快照再还原一次，**损坏态回来了** ⇒ 回滚本身是可逆的，而这次撤销**又**留下
  了一张自己的安全快照；
- **没有东西可留的时候就不留**：仓库不在那里时还原照样成功，但**不产生**安全快照，磁盘上
  的对象数**一个都不多**。

`[FACT]` 2026-11-25 又补了三条断言，它们回答的是一个更基础的问题：**还原出来的东西，
git 还能不能用**：

- 还原之后，**那个目录仍然是一个 git 肯操作的仓库**（`git rev-parse --git-dir` 成功）✓；
- 撤销之后，同样 ✓；
- 撤销之后，**那个 blob 仍然读得到、内容未变** ✓ —— 损坏没有碰过它 ✓，所以撤销必须把它
  原样留下 ✓。

> `[FACT]` 这三条断言是**被一个真缺陷逼出来的** —— 见下面那一节。

### 这道门禁抓到的真缺陷：还原会丢掉空目录

`[FACT]` 2026-11-25：**还原一个仓库时，一个不含任何文件的目录会消失** ⇒ 裸仓库少了
`refs/` ⇒ **`git` 不再认它是仓库**（`fatal: not a git repository`）⇒ 还原出来的东西
**git 用不了**。

- `[FACT]` **它只咬「撤销」那条路**，而那正是回滚的退路。备份那张快照拍的是**完好**的仓库
  ✓，`refs/heads/main` 是个文件 ✓ ⇒ `refs/` 会被那个文件带回来 ✓ ⇒ 还原出来的是好仓库 ✓。
  而**安全快照**拍的是**损坏后**那份状态 ✓ —— 损坏把 `refs/heads/main` 删了 ✓，`refs/heads/`
  成了**空目录** ✓ ⇒ 归档只带文件 ⇒ 空目录不在里面 ⇒ 撤销还原出来的仓库**少了 `refs/`**
  ⇒ 不是仓库了 ⇒ ⇒ **回滚的退路本身是坏的** ✓。
- `[FACT]` **为什么之前没被发现**：旧的那条断言问的是「撤销后 blob 还在不在」✓ —— 它以为
  损坏碰过那个 blob ✓，而损坏**没有**碰 ✓。于是在一个**不被 git 认作仓库**的目录里，
  `git cat-file` 本来就**失败** ✓ ⇒ blob 读作「不在」✓ ⇒ 断言**因为错误的原因而绿** ✓ ——
  它测的不是它声称的东西 ✓。
- `[FACT]` **怎么修的**：快照的**元数据**现在记下**一个文件都没有的目录** ✓（格式版本 2 ✓），
  还原时把它们建回来 ✓，路径与文件名走**同一条**校验 ✓。版本 1 的快照**仍然读得动** ✓
  （少的那一项有默认值 ✓），但它**还原不出空目录** ✓ —— 它**从来没记过** ✓。一个**不认识
  的版本**现在会被**拒绝** ✓，不是猜着读 ✓。

### 断言数契约：为什么是精确值而不是下限

`[FACT]` 脚本在最后断言「这次运行做的断言数正好是多少」。比较的是 **85** 而不是 86，原因
是求值顺序：这条断言本身也是 86 条里的一条，而 `-Actual` 在 `Add-RegressionCase` 记录它
**之前**求值 ⇒ 这一刻的计数是另外 85 条。

`[FACT]` 用**精确值**而不是下限，是因为下限留着一个真实的洞：registry 是读进 `$registryDoc`
再用的，失败路径调的是 `Write-Fail` —— 它**只打印，不记一条 case**
（`scripts/lib/regression-common.ps1`：`Write-Fail` 是 `Write-Host`，`Add-RegressionCase`
才是计数的那个）。所以 registry 读不出来时，那条「registry 不再知道这个磁盘」的断言会被
**跳过**，而整个运行仍然是绿的 —— 报告会说 85 条全过。精确计数把这个洞堵上：那时计数是
84，这条断言就红了。

> `[FACT]` 改这条之前，原脚本写的是「57 条 / 下限 53」——两个数**都不对**：静态站点是 58
> 条，条件断言是 **3** 处（每处 1 条），所以绿跑是 58、下限是 55。

### 变异证明

| 变异 | 期望 | 实测 |
| --- | --- | --- |
| 还原时**不建回空目录**（修复前的行为） | 失败并点名 | `exit 1`，**2 / 86 条红**：`the undo left a repository git operates on`（`git does not recognise the undone repository as a repository`）、`the undo left the blob readable and unchanged`（expected=`cloud e2e payload` actual=``） |
| 把安全快照挪到**交换之后**取（于是它抓到的是还原**带进来的**状态，而不是被替换掉的状态） | 失败并点名 | `exit 1`，**6 / 86 条红**：`the undo put the damaged HEAD back`（实际 `ref: refs/heads/main`）、`the undo left the branch ref deleted, as the damage had it`、`the undo put the marker file back`、`the undo brought the damaged content back`、`the restore into a missing repository says there was nothing to replace`、`the restore into a missing repository printed no safety snapshot key`。另有 `the restore with nothing to replace left no new object on the disk` **取决于秒**（同一条变异两次实测分别是 7 条红与 6 条红）⇒ 不计入契约，机制见「可执行的变异清单」一节 |
| 还原 | 绿 | `exit 0`，86 条全过 |

`[FACT]` 这两个变异挑的都是**语义**而不是**存在性**：安全快照照样被写了、key 照样被打印
了、断言照样过了大半 —— 只有「它抓的是**替换前**的状态」与「空目录有没有回来」这两件事变了，
而那正是 §2.4 要保证的。

### 刻意不验证的部分

- `[FACT]` 不测库层：`src/cloud/backup.rs` 测了，脚本不重复。
- `[FACT]` 不证明对**托管** S3 服务的回滚：端点是本仓自己的 object store，与
  `scripts/verify-s3-vault.ps1` 用的是同一个。
- `[FACT]` 不覆盖**真实**的云盘凭据：`GITGIT_CLOUD_*_ACCESS_KEY` /
  `GITGIT_CLOUD_*_SECRET_KEY` 走环境变量，脚本每次现铸一个一次性 secret。
- `[FACT]` **Google Drive 面不在端到端门禁里** ✓：端到端跑的是 **S3 面** ✓（对着仓内
  自建的对象存储 ✓）。Drive 面的验证在**库层** ✓ —— `src/cloud/drive.rs` 的 `mod tests` ✓
  起一个**本地 mock Drive 服务端** ✓ 跑真 HTTP ✓（分页 ✓、Bearer 头 ✓、token 请求体 ✓、
  Drive 改名被拒 ✓、refresh token 被拒时报出变量名 ✓）。真实 Google Drive 端点仍
  **未验证** ✓（见 ADR-0025 §5 ✓）。

## 四道端到端门禁：它们各自证明什么（2026-11-29）

`rust-backend.yml` 的 `integration` job（`ubuntu-latest`）里有四道门禁，每一道都把**产品的二进制**跑一遍。库测试看不见二进制层的问题 —— 每个 `gitgit key *` 子命令里的 `Handle::current().block_on` panic 就是这么躲过去的。

| 门禁（job 里的 step 名） | 脚本 | 证明什么 |
|---|---|---|
| `gitai end-to-end against a mock provider` | `scripts/verify-gitai-e2e.ps1` | `gitai commit --from-diff` 真把 diff 收集起来、给不可信内容打标、把埋的密钥脱敏、拼成请求发出去并解析回答 |
| `gitremote end-to-end against real git repos` | `scripts/verify-gitremote-e2e.ps1` | 远端注册表落盘并在**新进程**里读得回来；`sync` 真把远端的提交搬进受管仓库，而那个仓库**服务得出**它 |
| `cloud end-to-end against this repository's own object store` | `scripts/verify-cloud-e2e.ps1` | 云盘连接、真裸仓库备份、真损坏、真还原、**还原可撤销**、无物可留时不留快照 |
| `S3 credential vault end-to-end against this repository's own object store` | `scripts/verify-s3-vault.ps1` | 凭据库经 S3 后端的完整往返：桶建好且版本化、未签名请求 403、产品二进制读写删全链路、列表里没有幽灵条目、版本条目带着它指向的字节的摘要 |

> `[FACT]` 第四道门禁原本**不在任何 workflow 里** —— 它是给运维用的部署验证脚本，只在有人手动跑它时才跑 ⇒ ⇒ 「一条只有人记得才跑的门禁不是门禁」⇒ ⇒ 2026-11-29 接进 CI ✓（`CARGO_TARGET_DIR` 指向 UT 层已经编译过的目录 ⇒ ⇒ 不额外付一次冷编译 ✓）。

### 每道门禁都有一条「因为错误的原因而绿」的断言

| 门禁 | 曾经的假绿 | 现在断言的是 |
|---|---|---|
| `gitai` | 「请求体里有 `REDACTED`」—— 而 system prompt 本身就写着这个词 ⇒ **永远不可能失败** | 计数（样板 1 个 + 每个埋的密钥 1 个 ⇒ 至少 3 个）；外加「diff 自己的文本到了 provider」「Authorization 头带的是那个 key，且 key 不在 body 里」 |
| `gitremote` | 「sync 之后远端跟踪 ref 指向对的 sha」—— 而 `git rev-parse --verify` **不管那个对象在不在**都这么回答 ⇒ ⇒ 「ref 建好了、对象没来」也能过 | 对象真的在（`cat-file -t`）、仓库仍然自洽（`fsck`）、受管仓库**服务得出**它（分支在、HEAD 解析得到、clone 带得到）、第二次 sync 说 `up-to-date`；注入检查改查**子进程真正的工作目录**，且 marker 的名字是 `.pwned2`（**带点**） |
| `s3-vault` | 「列表里有 `openai` 这一行」⇒ 多出幽灵行照样过；「版本输出里有一行以 `v1` 开头」⇒ 摘要错了也照样过 | 列表里**没有**内部对象（sidecar / 附件槽）；版本条目带着**实际存进去的那些字节**的 sha256 与字节数 |
| `cloud` | 「撤销后 blob 还在不在」—— 而损坏**根本没碰**那个 blob ⇒ 于是在一个 git 已不认的目录里 `cat-file` 失败、blob 读作「不在」⇒ 断言**因为错误的原因而绿**，而它底下压着一个真缺陷（还原丢空目录） | 正面问法（blob 仍可读且未变）+ 「还原后 / 撤销后那个目录仍是 git 肯操作的仓库」 |

### 变异证明

每一条新断言都被**临时改动逼红过一次**，随后逐一还原 ⇒ ⇒ 「门禁必须被喂过失败输入才算数」这条规则，第一次在这四道门禁上被逐条执行：

| 变异 | 实测 |
|---|---|
| 还原时不建回空目录 | `exit 1`，**2 / 86 条红**：`the undo left a repository git operates on`、`the undo left the blob readable and unchanged` |
| 把安全快照挪到交换之后取 | `exit 1`，**6 / 86 条红**（撤销的四条 + 无物可留那两条）；另有一条**取决于秒**，不计入契约 |
| 让提交对象「不跟着 ref 一起到」 | `exit 1`，**3 条红**：`the synced commit object is not in the server repo`、`the server repo is not self-consistent after the sync`、`a clone of the managed repository failed` |
| 少埋一个密钥 | `exit 1`，脱敏**计数**那条红（而旧的**存在性**检查照样绿 ⇒ 这就是「不可能失败的检查」长什么样） |
| 把 diff 的一行改名 | `exit 1`，「diff 没有到 provider」那条红 |
| 喂一个未过滤的列表 | `exit 1`，「列表里有内部对象」那条红 |
| 换掉期望的摘要与字节数 | `exit 1`，版本条目那两条红 |

> `[FACT]` 这七条**现在是可执行的**：`scripts/verify-gate-mutations.ps1` 会把每一条跑一遍，
> 要求门禁**红在指定的断言上**，再按字节还原。见下一节。

> `[FACT]` 一条**因为错误的原因而绿**的断言，比没有断言更糟：它把下一个缺陷藏在后面。发现它的办法不是「读一遍断言」，而是**问「它凭什么绿」**，再**用变异把它逼红**。

## 可执行的变异清单：`scripts/verify-gate-mutations.ps1`（2026-11-29）

上一节那张变异表是**一次下午的记录**，不是**一条会一直重跑的检查**。表格回答的是
「2026-11-29 那天，那道门禁还会咬人吗」；它不回答「下个月它还会咬人吗」。

`[FACT]` `scripts/verify-gate-mutations.ps1` 把那张表变成**可执行**的清单。每一条变异走
同一条四步：

| 步骤 | 做什么 | 为什么必须是这一步 |
| --- | --- | --- |
| 1 | **先跑一遍门禁，要求它是绿的** | 一道本来就红的门禁证明不了任何事 |
| 2 | 改一个文件（产品源码或门禁夹具） | 改的必须是「门禁声称要检查的那件事」 |
| 3 | 再跑一遍门禁，要求它**红**，而且**红在指定的那些断言上**，并且**退出码是 1** | 「门禁红了」不是结论，「门禁红在这些断言上」才是；退出码 1 才是「跑完并判红」—— 被杀掉的门禁即使已经打印了预期的失败，也不算 |
| 4 | **按字节**还原，校验还原前后 SHA-256 相同，**再重建一次二进制** | 文本模式的还原会顺手改掉行尾；还原后与变异前不逐字节相同，就不是还原；而两道门禁**不自己构建**，它们用的是 target 目录里那份 —— 那份是被**变异源码**编译出来的 |

`[FACT]` 锚点按 `\r?\n` 匹配，所以它不依赖检出时是 CRLF 还是 LF。`-CheckAnchors` 单独检查
这件事，把「锚点漂移」和「门禁不咬人」分开报。

`[FACT]` 变异**一个一个跑**。两轮同时改同一个文件，会互相覆盖对方的还原，最后留在树里
的是**变异态**，而两轮的日志都写着「RED」。

`[FACT]` 它**不是自动门禁**：它要改工作树，所以它是**人**按故意去跑的脚本。自动门禁是
它驱动的那四道。

### 清单里的七条变异

| id | 改什么 | 门禁必须红在哪 | 红的条数 |
| --- | --- | --- | --- |
| `cloud-restore-empty-dirs` | `src/cloud/backup.rs`：删掉「重建空目录」那个循环 | 2 条 | 2 |
| `cloud-safety-snapshot-after-swap` | `src/cloud/backup.rs`：把安全快照那一段**挪到交换之后** | 6 条 | 6（+1 取决于秒，见下） |
| `gitai-one-fewer-secret` | `scripts/verify-gitai-e2e.ps1`：少埋一个密钥 | 1 条 | 1 |
| `gitai-diff-line-renamed` | `scripts/verify-gitai-e2e.ps1`：把 diff 的一行改名 | 1 条 | 1 |
| `s3vault-unfiltered-listing` | `src/server/vault.rs`：去掉内部对象的过滤 | 1 条 | 1 |
| `s3vault-wrong-digest` | `scripts/verify-s3-vault.ps1`：换掉期望的摘要与字节数 | 2 条 | 2 |
| `gitremote-commit-object-missing` | `scripts/verify-gitremote-e2e.ps1`：把服务端仓库的对象库清空 | 3 条 | 3 |

### 实测（2026-11-29，本机一轮 135–3108 秒 —— 机器上有没有别的仓在编译，差一个数量级）

| id | 门禁 | 基线 | 点名的断言 | 红的条数 | 还原 |
| --- | --- | --- | --- | --- | --- |
| `cloud-restore-empty-dirs` | cloud | 绿 | 2 / 2 | 2 | 逐字节一致（SHA-256 相同） |
| `cloud-safety-snapshot-after-swap` | cloud | 绿 | 6 / 6 | 6 或 7（另有一条**取决于秒**，见下） | 逐字节一致 |
| `gitai-one-fewer-secret` | gitai | 绿 | 1 / 1 | 1 | 逐字节一致 |
| `gitai-diff-line-renamed` | gitai | 绿 | 1 / 1 | 1 | 逐字节一致 |
| `s3vault-unfiltered-listing` | s3vault | 绿 | 1 / 1 | 1 | 逐字节一致 |
| `s3vault-wrong-digest` | s3vault | 绿 | 2 / 2 | 2 | 逐字节一致 |
| `gitremote-commit-object-missing` | gitremote | 绿 | 3 / 3 | 3 | 逐字节一致 |

`[FACT]` 「点名的断言」那一列是**契约**：每一次运行，那几条必须**红**。「红的条数」是那一次
运行里实际变红的总数 —— 它可以比契约多，因为一条变异常常会带出别的断言。

`[FACT]` 跑完之后工作树与开跑之前**逐行相同**（`git status --porcelain` 前后对比，不是
「工作树干净」—— 别人的在制品不该让这一轮变红），七个被改过的文件每一个的 SHA-256 都与
变异前相同。

### 有一条断言**取决于秒**，所以它不在契约里

`[FACT]` 安全快照那条变异，除了上面六条，还有一条
`the restore with nothing to replace left no new object on the disk` **有时也会红**。

`[FACT]` 机制：安全快照的 key 是 `created_unix`（**秒**）加上内容的摘要
（`src/cloud/backup.rs::safety_snapshot_key`）。变异之后，撤销与「还原到空处」这两步
拍的是**同一个**仓库 —— 好的那个 —— 所以两个 key 只差那个秒。落在同一秒里，它们就共用
一个 key，第二次上传覆盖第一次，对象数没有变长，于是那条断言**保持绿**。

`[FACT]` 同一条变异，两次实测分别是 **7 条红**和 **6 条红**。

`[INFERENCE]` 那条断言本身没问题：**未变异**的产品在「还原到空处」时根本不会拍安全快照，
对象数不可能变长，它是确定性的绿。不稳定的是**变异**的红集合 ⇒ 不稳定的那条被排除在
契约之外，而不是被当成偶发失败放过。

### 这一轮改掉了静态表里的三处错字

`[FACT]` 静态表里，安全快照那条变异点的七条断言中：

- `the undo's safety snapshot is not the one it just restored` —— **实测是绿的**（它是
  `[pass]` 行）；
- 真的红、而表里没有的是 `the restore into a missing repository says there was nothing
  to replace`；
- 表里写的「计数那条」也不是 —— 计数断言（`the run made exactly the number of assertions
  it is expected to make`）**没有红**。

`[FACT]` 静态表里 `gitremote` 那条变异写的是「2 条红」，实测是 **3 条** —— 第三条是
`a clone of the managed repository failed`：没有那个对象，受管仓库连 clone 都做不了。

`[INFERENCE]` **条数**对得上而**内容**对不上，是这种表最容易腐烂的地方：条数是一个可以
心算的数字，内容是一串名字。一串名字里混进一个从没红过的断言名，下次有人照着它去改脚本，
会去改一条**不存在**的失败。

### 这套判据自己先犯过一次同样的错

`[FACT]` 这个脚本的第一版把标记拿去和门禁的**整段输出**比对。门禁会打印它做出的**每一条**
断言的名字 —— 通过的也打印 —— 所以「输出里含有这个名字」会被一条 `[pass]` 行满足。

`[FACT]` 它的后果是实测出来的：`cloud-safety-snapshot-after-swap` 那条变异带着标记
`the undo's safety snapshot is not the one it just restored` 报「绿」，而那条断言**当时
是 `[pass]`**。判据**因为错误的原因而绿** —— 正是这个脚本要消灭的失败模式本身。

`[FACT]` 现在标记只与**红了的那些断言**比对，红名单是从门禁自己的失败输出里解析出来的
（`[fail] <名字> :: <详情>`，以及自带助手的门禁那种 `FAIL: <消息>`）。门禁的收尾汇总行
（`FAIL: 2 of 86 assertions failed`）被排除 —— 它是**汇总**，不是一条断言。

### 一条诚实的说明：那条「提交对象没跟着 ref 一起到」是**故障注入**

`[FACT]` git **拒绝**写一个指向不存在对象的 ref（`update-ref` 会报
`cannot update ref ... with nonexistent object`）。所以「ref 建好了、对象没来」这个状态
**无法通过 git 自己的 ref API 产生**。

`[INFERENCE]` 因此 `gitremote-commit-object-missing` 这一条测的**不是**产品的某条路径，
而是**门禁能不能发现**这个状态：它把服务端仓库的对象库清空，再要求门禁在
`cat-file -t`、`fsck --connectivity-only` 与 `git clone` 上变红。写清楚这一点，比让表格
看起来「什么都能证明」重要。

### 怎么跑

```text
pwsh -NoProfile -File scripts/verify-gate-mutations.ps1 -List          # 看清单
pwsh -NoProfile -File scripts/verify-gate-mutations.ps1 -CheckAnchors  # 只查锚点
pwsh -NoProfile -File scripts/verify-gate-mutations.ps1                 # 跑全部
pwsh -NoProfile -File scripts/verify-gate-mutations.ps1 -Only cloud-restore-empty-dirs
```

`[FACT]` 它需要 `cargo` 在 `PATH` 上（三个门禁要构建产品二进制），并且**会改工作树** ——
在别人的检出上跑之前先看一眼 `git status`。它跑完会写一份 JSON 报告
（`target-regression/gate-mutations.json`），里面有每一条变异的红名单与还原前后的 SHA-256。

## 触发器定义

> `[FACT]` 2026-10-24 核验：下表逐字段核对自**六个** workflow 的 `on:` 块，不是凭印象写的。
> **paths 过滤
> 本身是有历史教训的**：`gm-desktop.yml` 曾漏掉根 `Cargo.toml` / `Cargo.lock`，
> 于是一次只改这两个文件的提交绕过了整个 workflow，一个陈旧 lock 造成的失败
> 整整一天没人看见。现在两个桌面 workflow 都显式列出根 manifest。
>
> `[FACT]` 本次核验推翻了本表的一处旧记录：上一版把 `rust-backend` 的「其它」
> 列写成 `—`，而该 workflow 的 `on:` 块里自 PR #43 起就有第三个触发器
> `schedule:`（`- cron: '17 4 * * 1'`，每周一 04:17 UTC）。漏记的不是一条
> 无关紧要的触发器——**它正是让 RUSTSEC 扫描在源码不动时也能按时跑的唯一机制**，
> 详见「依赖审计 ratchet」一节。

| workflow | push | `pull_request` | 其它 |
| --- | --- | --- | --- |
| `gm-console` | `dev` / `main` / `feature/gm-console-v0.1` | `dev` / `main` | — |
| `rust-backend` | `dev` / `main` / `feature/gm-console-v0.1` / `feature/gm-desktop-v0.1` | `dev` / `main` | **`schedule`：每周一 04:17 UTC（`cron: '17 4 * * 1'`），只跑 `audit` job** |
| `gm-desktop` | `dev` / `main` | `dev` / `main` | — |
| `gm-desktop-bundle` | `dev` / `main` | `dev` / `main` | `workflow_dispatch` |
| `frontend-audit` | `dev` / `main` | `dev` / `main` | `schedule`（每周一 04:17 UTC） |
| `release` | — | — | **tag `v*`** + `workflow_dispatch`（需传 `tag`） |

`[FACT]` `rust-backend` 的每周触发是**刻意窄**的：该 workflow 的 `test` job 与
`integration` job 都带 `if: github.event_name != 'schedule'`，所以**排程只跑
`audit` job**（含本节新增的 ratchet 步骤）。最贵的那两个 job 不进排程。

`[FACT]` **路径过滤清单（2026-10-25 更新）**：下列清单原本是各 workflow **workflow 级
`paths:`** 的内容。2026-10-25 起，它们**同时**是 job 级检测的「区域」模式列表
（见「深门禁强制化」一节），逐字未改：

- `gm-console`：`apps/gm-console/**`、`src/server/api.rs`、自身
- `rust-backend`：`src/**`、`Cargo.toml`、`Cargo.lock`、`scripts/**`、自身
- `gm-desktop`：`apps/gm-desktop/**`、**根 `Cargo.toml` / `Cargo.lock`**、自身、
  **本仓 ratchet 的两个输入（`scripts/advisory-baseline.json`、
  `scripts/check-advisories.ps1`）**
- `gm-desktop-bundle`：`apps/gm-desktop/**`、**根 `Cargo.toml` / `Cargo.lock`**、
  **自身与 `gm-desktop.yml`**、**`src/**`**
- `frontend-audit`：`apps/gm-desktop/**`、`apps/gm-console/**`、
  `scripts/frontend-advisory-baseline.json`、`scripts/frontend-advisory-check.ps1`、自身

`[FACT]` **两者的区别很要紧**：**`push` 触发器仍然保留 workflow 级 `paths:`**
（直接推分支不是 PR），而 **`pull_request` 触发器上的 workflow 级 `paths:` 已经
去掉**——过滤搬进了 job 内部。所以「这张清单」现在同时是「push 触发器的过滤条件」
和「PR 触发器里 job 级检测的区域模式」。

`[FACT]` 后两条是有理由的，不是顺手多写：`gm-desktop-bundle` 要跑
`tauri build`，而 `src-tauri/Cargo.toml` 通过 `path = "../../.."` 按路径依赖根
crate，所以改根 manifest 能打断它的构建；而一个构建同一 crate 的 workflow 必须对
「那个 crate 怎么被构建」的变化有反应，所以它同时监听 `gm-desktop.yml`。

`[FACT]` `gm-desktop-bundle` 的 `src/**` 是与 `gm-desktop.yml` **有意不同**的：
桌面端二进制链接根 crate 的 library target，改 `src/**` 同样能让 macOS / Linux
上的 `tauri build` 编译失败。上一版本表漏记了这一条。

`[FACT]` `gm-desktop` 的 `scripts/` 两条是本仓 ratchet 落地时补的：该 workflow 的
`audit` job 现在会读 `scripts/advisory-baseline.json`、跑
`scripts/check-advisories.ps1`，**门禁依赖的文件若不在 `paths` 内，改动它们就不会
重新评估这道门禁**——与「陈旧 lock 整整一天没人看见」是同一类漏洞。补进去只会让
run 变多，绝不会变少。

`[FACT]` `frontend-audit` 的 `paths` 不含 `scripts/**` 通配 —— 它只关心两个前端
的依赖树、自己的基线文件与自己的 checker；`scripts/**` 里其它脚本的改动
（Rust 侧回归脚本等）与 npm 告警无关。

> `[FACT]` `schedule` 那一行是必要的：npm 告警库是**自己长**的，只在源码变动时
> 才跑的扫描，只能以「源码碰巧变动的频率」来评估「有没有已知漏洞」。这与 Rust 侧
> `audit` job 加每周 `schedule` 是同一个理由。`[FACT]` `paths` 过滤**不适用于**
> schedule 触发：定时运行总是执行，用默认分支上的 workflow 与基线。

`[FACT]` `release` 的触发条件与前几个根本不同：前几个由 push / PR 触发，
`release` 只由 **打 tag** 或 `workflow_dispatch` 触发。这就是为什么「打 tag」是一个
不可撤销的动作，也是为什么 MSI 证书未配置时 release 会在 `msi` job **失败关闭**
而不是静默产出未签名包——`draft: true` 是整条发布链路的安全性支点。

## 依赖审计 ratchet（2026-10-24）

> `[FACT]` **plain `cargo audit` 只在「漏洞」上失败。** `unmaintained` /
> `unsound` / `yanked` 这三类，它一律只打印警告、退出码 0。所以**一条新披露的
> advisory 只要落在这三类里，就会一声不响地过 CI**。

这不是假设：本仓已经为同一种形状付过一次账 —— `scripts/regression-baseline.json`
里的 UT 计数契约曾长期无人执行，2026-10-05 → 2026-10-21 之间有 **28 个测试**
悄悄落地（见 `rust-backend.yml` 中该 job 的注释）。

本仓的两份 lock 现在各有一份基线：`scripts/advisory-baseline.json`。
`scripts/check-advisories.ps1` 把 `cargo audit --json` 的结果与基线逐条比对：

| 情况 | 判定 |
| --- | --- |
| cargo audit 报了、基线里没有 | **失败**，并点名是哪一条 |
| 基线里有、但已不再适用（advisory 消失 / 版本修好） | **不失败**，只作信息提示「N 条基线条目不再适用，请更新基线」 |
| 基线条目引用的 advisory ID 在 advisory 数据库里根本不存在 | **失败**，并点名——伪造或写错的条目不能留在基线里 |

`[FACT]` 这道门禁是**加法**：plain `cargo audit` 那一步原封不动、照常失败于漏洞；
没有任何 `--ignore`、没有 `audit.toml` 白名单，也没有拿 `-D warnings` 当门禁
（现存这 5 条传递依赖去不掉——两条 gtk 0.18 链（`glib`、`proc-macro-error`）与三条
zbus 链（`zbus_names`、`zvariant`、`zvariant_derive`），各自的约束写在基线的 `note`
里；拿它当门禁只会得到一道永远红的门禁，而永远红的门禁等于没有门禁）。

`[FACT]` checker **解析 JSON**，不去 grep 文本输出里的 advisory ID：子串匹配会被
描述、URL 或注释里出现的同一个 ID 满足，这正是本仓已经踩过的那类假通过。

两道门禁各自落在谁身上：

| lock | 位置 | 触发时机 |
| --- | --- | --- |
| 根 `Cargo.lock` | `rust-backend.yml` 的 `audit` job | push / PR + **每周一 04:17 UTC 的排程** |
| `apps/gm-desktop/src-tauri/Cargo.lock` | `gm-desktop.yml` 的 `audit` job | push / PR（**无排程**） |

`[PROPOSAL]` **桌面端 lock 没有排程**，所以它只在桌面端有变动时才被评估；根 lock
则每周都会被评估一次。`rust-backend.yml` 之所以有排程，理由就写在它自己的注释里：
advisory 数据库是按自己的节奏长大的，只在源码变动时才扫描，等于「没有已知漏洞」
这句话只在源码碰巧变动的那几天成立。桌面端这条同样的理由成立，但本 lane 只补了
`paths`、未改触发器，故只记录。

本地跑法：

```powershell
pwsh -NoProfile -File scripts/check-advisories.ps1 -Scope all
```

`[FACT]` 退出码与回归三档一致：`0` 通过 / `1` 失败 / `2` setup 错误（找不到
cargo-audit、lock 或基线，或 advisory 数据库读不到——那种情况下这道门禁等于
什么都没检查，必须硬失败）。

## 分支保护与「永远跑的 gate」（2026-10-25）

`dev` / `main` 已开启 branch protection：要求 PR、要求解决对话、要求线性历史、
要求分支是最新的、stale review 自动失效、**管理员同样受约束**。

required status check 现在是 **`repo gate (always runs)`** 加上
**`scripts/ci/required-checks.json` 里登记的每一条**。那份 JSON 是**唯一事实源**，
本文不重复列出条目——它一变，重复的清单就成了过时的记述。

`[FACT]` **为什么不能要求「path 过滤的 workflow 里的作业」。** GitHub 文档
（"Required status checks"）写明：「If a workflow is skipped due to path
filtering, branch filtering, or a commit message, then checks associated with
that workflow will remain in a 'Pending' state. If you have required checks,
this will block the pull request from being merged.」也就是说，要求一个被 path
过滤掉的作业，会把**不碰那些路径**的 PR 永久堵死——它要等的 check 永远不会来。
本仓合并过纯文档 PR（#47 就是），这不是假想场景。

`[FACT]` **出路不是「不过滤」，是把过滤下沉到 job 内。** 同一份文档的另一处
（"Using conditions to control job execution"）写明：「A job that is skipped
will report its status as 'Success'. It will not prevent a pull request from
merging, even if it is a required check.」**被跳过的 job 报 Success，满足
required check；被过滤掉的 workflow 根本不跑，check 永远 pending。** 本仓
2026-10-25 起把五个 PR workflow 的 `paths:` 过滤从 workflow 层搬到了 job 内
（见下一节），深门禁因此**可以**被强制。

`[FACT]` `gate.yml` **没有** `paths:` 过滤，因此**每个 PR 都会跑、都会报状态**；
它跑的是「只能因为 PR 自身内容变红」的那部分检查：两个 crate 的
`cargo fmt --check`、生成的 per-user WiX 模板与其源文件的 SHA-256 是否一致、
桌面端的 lint 与 svelte-check。

`[FACT]` `gate` **刻意不含** advisory ratchet：那些门禁会因为**告警库增长**而
变红，那是关于世界的事实而不是关于这个 PR 的事实；这种 required check 会被
绕过，然后就成了摆设。ratchet 有自己的每周 `schedule` 就是为此。

`[FACT]` **branch protection 不管 tag。** 打 `v*` tag 触发发布构建这条路不受
`dev`/`main` 的保护约束，要挡住它需要单独的 tag ruleset 或人工纪律。

`[FACT]` `gate` 的作业名是 required check 的 context，所以**改名字等于换掉
required check**，会重新制造上面那个死锁。`apps/gm-desktop/tests/unit/repo-gate.test.ts`
把这个名字、以及「没有 path 过滤」这两件事钉住。

## 深门禁强制化：路径过滤下沉到 job 级（2026-10-25）

`[FACT]` 2026-10-25 之前，本仓**每个** PR workflow 都是 **workflow 级 `paths:` 过滤**。
后果是：深门禁（Rust 测试与审计、桌面端测试、跨平台打包、两个 advisory ratchet）
**全部只是咨询性的**——红了也不挡合并。要求它们当 required check 也不行，因为被
path 过滤掉的 workflow 根本不跑，check 永远 pending，反而把不相关 PR 永久堵死。

`[FACT]` 修法是**把过滤从 workflow 层搬到 job 内**：

| 层 | 被过滤时的行为 | 能否当 required check |
| --- | --- | --- |
| workflow 级 `paths:` | workflow 不启动，**什么都不报**，check 永远 pending | ❌ 反而堵死 PR |
| job 级 `if:` | job 被跳过，**报 Success** | ✅ 满足 required check |

`[FACT]` 机制由三样东西组成：

1. **`scripts/ci/changed-areas.ps1`** —— 算出本次变更命中了哪几个「区域」，
   每个区域输出一个 `area=true|false` 的 job output。五个区域：
   `rust_backend`、`gm_console`、`gm_desktop`、`gm_desktop_bundle`、
   `frontend_audit`。
2. **每个 workflow 的 `pull_request` 触发器去掉 `paths:`**，每个作业内部加一步
   检测，每个干活的步骤加 `if: steps.detect.outputs.<区域> == 'true'`。
3. **`scripts/ci/required-checks.json`** —— 登记哪些作业名是 required check 的
   context（GitHub 按**作业的 `name:`** 报 check，所以 context 字符串就是作业名）。

`[FACT]` **覆盖范围一个字节都没有变。** 五个区域的模式列表就是各 workflow 原来
`paths:` 块的逐字。`apps/gm-desktop/tests/unit/workflow-gate.test.ts` 把这份列表
钉住（它读脚本自己打印出来的模式列表，再与测试里记录的逐字比对），所以「改了什么
被门禁覆盖」这件事会出现在 diff 里。

`[FACT]` **`push` 触发器保留 workflow 级 `paths:`。** 直接推分支不是 PR，为每次
推 dev 付全部门禁的钱买不到 PR 已经买到的东西。

`[FACT]` **检测步骤放在作业内部，不是独立的 `detect` 作业。** 独立作业会让
「检测失败」变成「门禁被跳过」，而被跳过的门禁报 Success——绿色放行，正是这个
机制要消灭的死锁。放在内部，检测失败就让**这个作业**变红。

`[FACT]` **诊断性的 `if: always()` 上传刻意不加区域条件**：它们存在的意义就是把
**失败**那一步的日志/覆盖率交出来；加了条件就把唯一有用的那次产出拿走了。

`[FACT]` **变更集必须用 `git diff --no-renames --name-only`。** git 默认开启重命名
检测，只报重命名的**目标**路径：把 `src/foo.rs` 移到 `docs/foo.md` 时，`src/`
里的移除就整个消失，Rust 门禁会被**跳过**。实测（2026-10-25，临时仓库）：

```
git diff --cached --name-only              -> docs/foo.md
git diff --cached --no-renames --name-only -> docs/foo.md
                                             src/foo.rs
```

`[FACT]` 脚本的其它安全属性：**基线算不出变更集时非零退出**（绝不把「算不出来」
当成「什么都没变」）；**没有基线时（`schedule` / `workflow_dispatch`）所有区域都算
命中**（多跑一次门禁是安全的，少跑一次不是）；**模式里出现它实现不了的通配符时
直接报错**（当字面量比较会让门禁看起来在工作、实际匹配错文件）。

`[FACT]` 完整记录见 `docs/plan/deep-gate-enforcement.md`（含风险表、回滚流程与
验证计划）。

## Ulysses 接入步骤

### 1. 第一次 push dev 到 origin (Mavis 推)

```powershell
cd D:\GitGit
git checkout dev
git push origin dev
```

这一步触发两个 workflow 同时跑。预期:
- `rust-backend.yml`: ~3 min (含 cargo build cache miss + 75 test)
- `gm-console.yml`: ~5 min (含 pnpm install + vitest + vite build)

> `[TBD]` **注意：上述"预期"目前达不到。** 按「当前状态」一节的实测，两个 workflow
> 至今每次都红在 setup 步骤，实质 gate 一次没跑过。在 Lane A / Lane B 的修复合入
> `dev` 之前，push dev 的预期结果应当按 **red** 对待，而不是按上面两条的成功预期对待。

### 2. (可选) 跑一次手动试运行

GitHub UI: Actions → gm-console → Run workflow → branch: dev。
确认两 workflow 都成功。

> `[TBD]` 同上：手动试运行当前**预期也是红**。此步在 Lane A / Lane B 修复合入后才谈得上确认成功。

### 3. 后续 push 协议 (per 守门 9/8 15:29 自驱)

`feature/gm-console-v0.1` / `feature/gm-desktop-v0.1` 的 push 都会触发
相应 workflow。Mavis 已经写过 verifier + 自审代码, push 前会先在本地
跑 cargo test / pnpm test(若网络允许),不再每次都问 Ulysses。

### 4. 分支保护 (推荐, 接入后做)

GitHub repo → Settings → Branches → Add rule for `dev`:
- Require a pull request before merging
- Require status checks to pass before merging: `gm-console` + `rust-backend`

这是 CI 接入后的"门槛门"。

> `[TBD]` **暂勿启用。** 按「当前状态」，`gm-console` 与 `rust-backend` 目前每次都红；
> 若此时开启 "Require status checks to pass"，会把**所有**对 `dev` 的合并全部堵死
> （两个 check 永远不绿）。待 Lane A / Lane B 修复合入 `dev`、且这两个 check
> 至少各绿过一次之后，再启用本节的 status check 强制项。

## Secrets 配置

两个 workflow (`gm-console` / `rust-backend`) 都不需要 secret:
- `pnpm install` 走 npmjs.org 公网,无需 token
- `cargo test` 走 crates.io 公网,无需 token
- 不调任何需要 auth 的私有 registry

后续如果加 `apps/gm-desktop/src-tauri/` 的 Tauri 自动签名,会需要:
- `TAURI_SIGNING_PRIVATE_KEY` (base64 编码)
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`
- 触发 Tauri updater server 的 GH_PAT

这些等本地 app 二期合并时再加。

### MSI 代码签名证书：怎么进 CI（2026-11-11）

> `[FACT]` **证书还在采购中。** 签名链路本身已就位；发布路径**在证书存在时**强制
> （`sign-msi.ps1 -Required`），**没有证书时**跳过签名、发不签名的安装包并在 draft
> release 的正文与标题里如实写明（2026-12-11 改，见 `docs/plan/v0-tasks.md` 决策日志）。
> 仓内**没有**任何证书，所以下面这两个 secret **目前是未设置状态**。这不是缺陷，是采购未完成。

| 环节 | 内容 |
| --- | --- |
| Repository secret | `MSI_SIGN_PFX_BASE64` = `signing.pfx` **文件本身**的 base64（不是 `.cer`）；`MSI_SIGN_PFX_PASSWORD` = 导出该 pfx 用的密码 |
| 谁来设置 | **仓库管理员**：Settings → Secrets and variables → Actions → Repository secrets |
| 在 workflow 里怎么变成环境变量 | `secrets.MSI_SIGN_PFX_BASE64` → `GITGIT_MSI_PFX_BASE64`；`secrets.MSI_SIGN_PFX_PASSWORD` → `GITGIT_MSI_PFX_PASSWORD` |
| 什么时候可用 | **只在有这些 secret 的上下文里**：`release.yml`（打 `v*` tag 或 `workflow_dispatch`） |
| 什么时候不可用 | **fork 的 PR 上没有**：GitHub 不向 fork 的 PR 下发 repository secrets。`[INFERENCE]` 同仓分支的 PR 是拿得到的——所以 `gm-desktop.yml` 的日常 `msi` job 读同一个 secret，但**不带** `-Required`，有就签、没有就跳过 |
| 缺了会怎样 | **完全没有这个 secret，或这个 secret 存在但值为空** → `release.yml` 的断言步与签名步被 `if:` 跳过（条件读到的都是空串），MSI 不签名，draft release 照常产出，正文写 `**Unsigned.**`、标题带 `(unsigned draft)`。**只有一半**（`MSI_SIGN_PFX_BASE64` 非空而密码缺失）→ 条件成立，断言步照跑并**红**，**不产出任何 release**：`draft-release` job 被跳过，草稿 release 根本不会创建。`[FACT]` 这个条件**分不出**「没设」与「设了但为空」——两者到达环境里都是空串 |

`[FACT]` 秘密**只以环境变量**的形式投递：workflow 里是 `env:` 映射，不是命令行参数，
所以口令既不会进命令行，也不会进日志行。

`[FACT]` `release.yml` 的 `msi` job 在**构建之前**先跑
`apps/gm-desktop/scripts/assert-signing-config.ps1 -Required`
（`Assert the signing material is configured` 步）：**先断言证书在不在**，再花十几分钟
构建。半配置的材料在第一分钟就红，而不是构建完才红。该步带
`if: env.GITGIT_MSI_PFX_BASE64 != ''`，读的是 **`msi` 作业级 `env:` 映射**——`secrets`
上下文不能用在 `if:` 里，用了 GitHub 会直接拒绝整个 workflow 文件（实测：run
`48821452336` 创建即失败、jobs 总数 0）。`[FACT]` 因此「设了但为空」**不会**让这一步
跑起来：空值与没设到达环境里都是空串，两步都被跳过、MSI 不签名；只有
`MSI_SIGN_PFX_BASE64` 非空而密码缺失时，断言步才跑并红。

`[FACT]` 断言脚本的失败消息说清三件事：缺的是哪个变量（以及是没设、还是只有空白）、
证书怎么投递（secret 名、环境变量名、谁设、什么时候有）、以及后果（**不产出任何
release**）。它**从不打印证书内容或口令**。

`[FACT]` 这道断言的测试是
`apps/gm-desktop/scripts/test-assert-signing-config.ps1`，在 `gate` workflow 里
**每个 PR 都跑**，喂的是**假哨兵值**，仓内不存在真证书。

## 已知限制 (V0.1 baseline)

1. ~~**minIO e2e 不在 CI gate** — `#[ignore]` 测试需要 minIO server,
   V0.1 用自托管 runner 二期接入~~ —— **已解除（2026-10-25）**：S3 服务端换成本仓
   自建（`src/objectstore/` + `gitgit-objectstore`），两条 vault e2e 测试摘掉了
   `#[ignore]`，**自己在进程内起服务端**（监听端口 0、桶显式建出来并开版本化）。
   它们因此在**不带 `--ignored`** 的普通 `cargo test` 里真的跑，已经在 CI 的
   `test` 作业里被持续覆盖。`[FACT]` 服务端是本仓自己的代码，所以这条路径不再
   需要任何容器运行时或第三方 S3 服务端。
2. **完整 Tauri 打包（`.msi` / `tauri-action` / 多 OS matrix）仍不在 CI** — 部分解除
   （2026-10-02）：`apps/gm-desktop/**` **已加入 paths**（新增 `gm-desktop.yml`），
   桌面端改动现在会触发 CI；`pnpm lint` / `pnpm check` / `pnpm test` / `pnpm build` /
   `src-tauri` 的 `cargo check` 已在 run `36975561146` 全绿。
   **仍未覆盖**的只有真正的跨平台打包：`cargo tauri build` 产 `.msi`/`.dmg`/`.deb`
   及其签名与 updater，需要 `tauri-action` + (macos-latest / windows-latest /
   ubuntu-latest) matrix。二期接入时在现有 `gm-desktop.yml` 上追加一个
   `needs: build` 的独立 job 即可。
   —— **2026-10-05 再次解除（部分）**：`gm-desktop-bundle.yml` 已落地，
   `.dmg` / `.deb` / `.appimage` 三个 target 各自有独立 job 并通过结构校验，
   见「跨平台打包 CI」一节。`[FACT]` 本条的"追加 `needs: build`"建议**未被采纳**：
   msi lane 的报告已论证 `needs` 会让一个 gate 变红掩盖另一个，且慢 job 与快 job
   不应共享 `cancel-in-progress: true`（见该报告第 6 节），故另起文件而非追加 job。
   `[FACT]` **仍未覆盖**：代码签名、Apple 公证（notarization）、Tauri updater 签名
   产物、以及把产物发布到 release —— 本仓无任何证书与 Apple 凭据。
3. **不跑 component / e2e** — vitest unit + playwright e2e 推到 V0.2
4. **~~实质 gate 零验证~~ —— 已解除（2026-10-02）** — `[FACT]` 该状态到此结束。
   `rust-backend` 的 fmt / clippy `-D warnings` / unit test / doc test / release build，
   与 `gm-console` 的 typecheck / lint / unit test / coverage gate / format check / build，
   **已在 run `36958860879` / `36958860895` 上全部真实执行并通过**。
   详见「修复后状态」。
5. **~~`gm-desktop` 的 `pnpm build` 无法通过~~ —— 已修复（2026-10-02）** — `[FACT]`
   该构建失败由 `svelte-spa-router@4.0.2` 引起：其 `Router.svelte:255` 导入并使用
   `afterUpdate`，Svelte 5 runes 模式禁止该 API，`vite build` 报
   `afterUpdate cannot be used in runes mode`。
   `[INFERENCE]` 该应用**从未有过可用的生产构建**，只是因为
   `apps/gm-desktop/**` 不在任何 workflow 的 `paths` 内，CI 看不到。
   修复方式：以 `$lib/router.ts`（约 90 行 hash 路由核心）+ `Router.svelte`
   替换该依赖，并移除 `svelte-spa-router`。同时修正了第二处契约不一致 ——
   原库是 hash 路由，而 `NotFound`/`RepoDetail`/`Repos`/`Sidebar` 用的是
   非 hash 锚点；现统一由 `href()` 产出 `#/...`。
   替换一个不可用的库却没有测试不可接受，故新增
   `tests/unit/router.test.ts`（23 个用例），测试数 40 → 63。
   `[FACT]` ~~完整 `tauri build` / `.msi` 仍不在 CI 内（见第 2 条）~~
   → **已过时。** `.msi` 已由 `gm-desktop.yml` 的 `msi` job 在 `windows-latest` 上
   真实打包并校验（PR #33 / #34），`release.yml` 也已在 tag 上端到端跑通过一次，
   产出 11 个资产的 draft release。见「跨平台打包 CI」与 `.dmg` / `.deb` 两节。

## Mavis 自动续做项 (per守门 #1 + 9/8 15:29 自驱)

- push dev 触发 CI 失败 → Mavis 自动诊断 + 修,不需 Ulysses 决策
- pnpm-lock.yaml 漂移 → Mavis 自驱 `pnpm install` + 锁文件更新
  - `[FACT]` 澄清（**2026-10-24 更正**，原文写于 2026-10-05）：仓内被 track 的 pnpm
    lock 文件**现在有两份** —— `apps/gm-desktop/pnpm-lock.yaml` 与
    `apps/gm-console/pnpm-lock.yaml`。原文说 gm-console 下没有 lock 文件，那是
    「当前状态」根因 2 的**历史**状态，同文「修复后状态」一节已经记录了
    `apps/gm-console/pnpm-lock.yaml` 的补齐与提交（2026-10-02）。两份 lock 文件
    现在都被 `frontend-audit.yml` 读取 —— 依赖告警门禁审的是 lock 文件，不是
    `node_modules`。
- 守门 #1 触发: docs 触达饱和 → Mavis 写新 docs commit, 不需问 Ulysses

## 触发器清单

> `[FACT]` **2026-10-25 更新：下面这些清单现在有两个身份。** 它们原本是各 workflow
> **workflow 级 `paths:`** 的内容；现在它们**同时**是 job 级检测的**区域模式列表**
> （见「深门禁强制化」一节），逐字未改。**`push` 触发器仍保留 workflow 级
> `paths:`，而 `pull_request` 触发器上的 workflow 级 `paths:` 已经去掉** —— 过滤
> 搬进了 job 内部，所以每个 PR 上这些 workflow 都会启动并报状态，命中区域的才做活。
> 下面的清单因此同时回答两个问题：「push 什么时候跑」与「PR 上哪个区域会被门禁覆盖」。

`gm-console.yml` 的 `paths` 包含:
- `apps/gm-console/**` — 任何前端文件变动
- `src/server/api.rs` — 后端 API 表面(影响前端类型)
- `.github/workflows/gm-console.yml` — CI 文件本身修改

`rust-backend.yml` 的 `paths` 包含:
- `src/**` — 任何 Rust 源码变动
- `Cargo.toml` / `Cargo.lock` — 依赖变更
- `scripts/**` — 任何脚本变动（含回归三档与依赖审计 ratchet）
- `.github/workflows/rust-backend.yml` — CI 文件本身修改

`gm-desktop.yml` 的 `paths` 包含:
- `apps/gm-desktop/**` — 桌面端任何变动
- `Cargo.toml` / `Cargo.lock` — 根 crate 按路径依赖，根清单变动会影响 `--locked` 类步骤
- `scripts/advisory-baseline.json` / `scripts/check-advisories.ps1` — 本 workflow
  `audit` job 里那道 ratchet 门禁的两个输入；门禁依赖的文件不在 `paths` 内，
  改它们就不会重新评估这道门禁
- `.github/workflows/gm-desktop.yml` — CI 文件本身
- `.github/workflows/gate.yml` — 永远跑的 gate 本身；桌面端单测钉住了它的性质
  （存在、没有 path 过滤、作业名就是 required check 的 context），改它就得跑那些测试
- `[PROPOSAL]` **缺 `src/**`**，与 `gm-desktop-bundle.yml` 有意不同的地方相同：
  桌面端二进制链接根 crate 的 library target，`src/**` 的改动同样能让编译失败。
  本 lane 未改 workflow 触发器，故只记录

`gm-desktop-bundle.yml` 的 `paths` 包含:
- `apps/gm-desktop/**` — 桌面端任何变动
- `.github/workflows/gm-desktop-bundle.yml` — CI 文件本身
- `.github/workflows/gm-desktop.yml` — 姊妹 workflow，其工具链/前置依赖变动会影响本 workflow
- `Cargo.toml` / `Cargo.lock` — 桌面端 crate 以 **path** 依赖根 crate，根清单变动会影响 `--locked` 类步骤
- `src/**` — `[FACT]` 与 `gm-desktop.yml` **有意不同**：桌面端二进制链接根 crate 的
  library target，`src/**` 的改动同样能让 macOS / Linux 上的 `tauri build` 编译失败
- `[PROPOSAL]` `gm-desktop.yml` 缺 `src/**`，存在同样的漏检面；该文件不属本 lane，未改

`frontend-audit.yml` 的 `paths` 包含:
- `apps/gm-desktop/**` / `apps/gm-console/**` — 任一前端的依赖树变动
- `scripts/frontend-advisory-baseline.json` — 基线本身（已知告警的记录）
- `scripts/frontend-advisory-check.ps1` — checker 本身
- `.github/workflows/frontend-audit.yml` — CI 文件本身修改
- `[FACT]` 另有每周一 04:17 UTC 的 `schedule`：`paths` 过滤**不适用于**定时触发，
  定时运行总是执行 —— npm 告警库是自己长的，只在源码变动时扫等于以源码变动的频率
  评估漏洞面

## 调试 CI 失败

1. 看 GitHub Actions tab → run 详情 → 哪个 step 红了
2. 下载对应 artifact (coverage / dist) 复现
3. Mavis 自动修(per 9/8 15:29 自驱): 不需 Ulysses 介入

## 接入决策项 (Ulysses 拍板项)

仅这些要 Ulysses 决策, 其他 Mavis 自驱:

1. **是否启用 branch 保护** — 推荐 yes(接入后第二周做)
   - `[TBD]` 但**前置依赖**已变化:两个 check 当前全红,启用 status check 强制项会堵死所有合并。
     需等 Lane A / Lane B 修复合入 `dev` 且各绿过一次后再启用(见上节「分支保护」)。
2. **是否要 nightly build** — V0.1 不需要, V0.2 加 cron schedule
3. **是否要 RGS-CI-OPS 角色读 GitHub Actions** — 团队权限, 不在技术 CI 范围