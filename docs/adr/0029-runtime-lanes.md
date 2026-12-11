# ADR-0029：跨 runtime 的车道 —— 把 MAGOS 的 lane 概念引入 GitGit

- 状态：**已接受**（2026-12-11）
- 编号依据：`[FACT]` `git ls-tree --name-only origin/main docs/adr/` 到 **0028**
  （`0028-per-user-cloud-disk-and-vercel-deployment.md`）⇒ 本文件是 **0029**。
  （本地主检出刻意陈旧，**不能**用来定编号。）
- 相关：ADR-0024（冲突仲裁，占用了 `Lane A–E`）、ADR-0026（git 逻辑原生化）、
  ADR-0027（协作层，占用了「车道」作为路线图单元）、ADR-0028（云盘与部署）
- 影响范围（本 ADR **不动代码**）：`docs/adr/`、`docs/requirements/`

---

## 0. 本 ADR 的一句话

`[PROPOSAL]` 把「**一个 runtime 独占的一条写工作区**」作为 GitGit 里
**跨 runtime 版本管理的基本单位**；它由**注册过的文件清单**定义，而不是由分支名定义。

---

## 1. 背景

### 1.1 「不同 runtime」在本仓已有定义

`[FACT]` `docs/requirements/00-requirements-definition.md` §28 **Agent Runtime Requirements**
（`AGT-REQ-001..009`）与 §29 **Codex Integration Requirements**（`CDX-REQ`）已经把
「runtime」定义成**代理运行时**：

| ID | 标题 | 优先级 |
| --- | --- | --- |
| AGT-REQ-002 | Human approve/reject gate on agent actions | P0 |
| AGT-REQ-005 | Scoped, workspace-isolated agent execution | P0 |
| AGT-REQ-006 | Resource limits on agent execution | P0 |
| AGT-REQ-008 | Multi-agent-framework interoperability via MCP | P1 |
| AGT-REQ-009 | Subagent / delegated-scope execution | P2 |

`[FACT]` §29 的 `CDX-REQ-002` 要求平台**作为 MCP server** 把能力暴露给
「Codex, Claude Code, Cursor, etc.」；`CDX-REQ-003` 要求平台**作为 MCP client**
把 Codex 等外部 agent 当作**受限执行者**调用，且其动作
「still subject to AGT-REQ-002 approval gating and AGT-REQ-005 scope isolation
as if it were a platform-native agent」。

`[INFERENCE]` 所以「不同 runtime」在本仓的既有含义是：
**平台原生 Agent Runtime 与经 MCP 接入的外部 agent（Codex / Claude Code / Cursor / MiniMax）**
—— 它们是**同一件事的多个执行者**，而不是 GitGit 自己的 server/desktop/CLI 进程。
本 ADR 按这个含义写。

`[DECIDED 2026-12-11]` 「不同 runtime」**只**指代理运行时，**不含** GitGit 自身的
server / desktop / CLI 三个运行时；因此 **§3.2 的版本语义不需要重写**。
理由有两条，都落在「这条决策会改变什么」上：

- `[INFERENCE]` 本 ADR 要强制的是「**谁在什么范围内写**」，其落点是 `owner`
  与**文件清单**。server / desktop / CLI 是**同一个产品的三种形态**，它们写的是
  **同一个仓库对象**、走**同一条写路径**、由**同一次发布**产出 —— 它们之间不存在
  「互相覆盖对方的写工作区」这种竞争；把它们算进 `owner`，`owner` 就从
  「谁在写」退化成「哪个二进制在跑」，语义作废。
- `[FACT]` server / desktop / CLI 之间的版本对齐**已有机制**：`release.yml` 的
  `verify the tag matches the declared version` 作业逐字比对 tag 与三处声明的版本号
  （`tauri.conf.json`、桌面 `package.json`、root `Cargo.toml`），不一致就红。
  那是**发布**问题，不是**车道**问题。

（此决策由 Mavis 代理拍板；推翻它只需要一条新的决策条目，不需要改写本节其余部分。）

### 1.2 现状缺口

`[FACT]` `AGT-REQ-005`（工作区隔离）与 `CDX-REQ-003`（外部 agent 受同一套隔离约束）
目前**没有落地机制** —— 需求文档里有条目，仓库里没有对应的强制点。实测证据（2026-12-11，对 `origin/main` = `37c3912`）：

- `git grep -n -i -E 'workspace.?isolation|isolated|scope.?isolation|AGT-REQ-005' origin/main -- src`
  ⇒ **0 命中**（退出码 1）。
- `git grep -n -i -E '\bclaim\b|manifest' origin/main -- src`
  ⇒ **10 命中，全部是注释里的英文单词 `claim` 与 `CARGO_MANIFEST_DIR`**：
  `src/config.rs:547`、`src/git/receive_pack.rs:831`、`src/remote/mod.rs:366`、
  `src/remote/sync.rs:59`、`src/repo/conflict.rs:1981`、`src/repo/conflict.rs:2405`、
  `src/server/vault.rs:1152`、`src/server/vault_versioned.rs:1320`、
  `src/server/vault_versioned.rs:1664`
  ⇒ **没有**「车道声明 / 文件清单」这个概念。
- `git ls-tree --name-only origin/main src/` ⇒ `ai  bin  cli.rs  cloud  config.rs  error.rs
  git  lib.rs  main.rs  objectstore  remote  repo  server`
  ⇒ **没有** `agent/` 或 `runtime/` 目录；`src/ai/` 是 provider 管道
  （`anthropic.rs  conflict.rs  diff.rs  keys.rs  mod.rs  openai.rs  prompt.rs
  provider.rs  registry.rs  sanitize.rs  stream.rs`），**不是** agent runtime。

`[INFERENCE]` 缺的是「**谁在什么范围内写**」的**可强制**记录：
没有它，两个 runtime（哪怕来自不同厂商）并行改同一个仓库时，
冲突只能在**合并时**被发现，而那时已经产生了互相覆盖的提交。

### 1.3 MAGOS 的 lane 提供了什么

`[FACT]` 以下全部读自上游 **v1.1.4**（tag `54bfe0c3f18fbb5d63a579d8b17c22bb00788647`）
的 `references/lane-split.md` 与 `SKILL.md` 原文：

- **「A lane is a registered file manifest before it is a branch.」**
  并行工作**在文件上相撞，不在分支名上相撞**。
- 注册顺序是硬规则：**No manifest, no lane** —— 先 `plan` 登记清单，
  再执行创建分支/worktree 的命令，登记必须是**独立的一步**。
- 「Modified」**相对集成目标**度量：每个 worktree 都含全部文件，
  一条 lane 只有在**该文件与目标不同**（已提交 / 未提交 / 未跟踪 / 进行中）
  或**已声明**它时，才算占有该文件。
- **拒绝只停掉新 lane**：既有 lane 永不被停止、修改、stash、合并、移动或通知；守卫只读它们。
- **Unknown is not safe**：集成目标歧义、读不到进行中的操作、
  锁住的 worktree 在磁盘上缺失、超过 120 个未合并本地分支、
  读不动的 claim 文件、守卫自身报错 —— **一律拒绝创建**，直到解决。
- 命名是**可强制的**：lane id 是主题 slug（1–3 词，`[a-z0-9][a-z0-9-]{0,23}`），
  **禁止**序号 / 通用名 / 保留名（`l1`、`lane-2`、`task3`、`integration`）；
  lane 分支**恰为** `agent/<set>/<id>`，worktree 目录名**以 `-<set>-<id>` 结尾**；
  其它拼写守卫以 **exit 24** 拒绝。
- 集成分支是 `agent/<set>/integration`，`set-plan` **同时**为它登记一条 claim。
- **乐观锁**：以 `revision` + `base` 登记，无人持锁；改计划必须
  `--amend --expect-revision <n>`。
- 生命周期：`--converge` 按**依赖顺序**把 lane 合进集成分支（**只**合进集成分支）；
  `--land` 在目标分支仍停在集成起点时做**一次** `--ff-only`；`--release` 退役整个 set。
- 完整性约束：**每条需求都被某条 lane 服务，且每条 lane 都服务某条需求**，否则 exit 24。
- 三层强制：`Contract`（仅建议）/ `Host hooks`（Claude Code、Codex、Hermes 的 PreToolUse）/
  `Git backstop`（每仓库 `arm` 安装的 `reference-transaction` 钩子，需用户批准）。
- 九条不变量（`SKILL.md` §）：一条活动 lane = 一个可写工作区；集成分支不是工作区；
  一条 lane 同一时刻只有一个写者；每条受管 lane 记录
  task / owner / base branch / base SHA / dependencies / acceptance criteria；
  证据胜过声明；只重写可安全重写的历史；集成串行化；侦察默认非破坏；**未知不等于安全**。

---

## 2. 术语边界（必须先划清，否则本 ADR 会和既有文档打架）

`[FACT]` 「lane / 车道」在本仓**已被两处占用**：

| 已有用法 | 出处 | 含义 |
| --- | --- | --- |
| `Lane A` – `Lane E` | ADR-0024 | 一条**开发分支** = 一个可独立评审 / 合并 / 回滚的工作单元 |
| 「车道」 | ADR-0027 | **路线图单元**（G4、C0–C8），带依赖与完成标志 |

`[INFERENCE]` ADR-0024 的 lane 与本 ADR 的 lane **方向一致但更弱**：
ADR-0024 的 lane 是「一条分支 + 一份评审记录」，**没有**文件清单、
**没有**乐观锁、**没有**集成分支、**没有**跨 runtime 的写者归属。
所以本 ADR 不是推翻 ADR-0024，而是给它**补上强制面**。

`[PROPOSAL]` 术语约定：

- **本 ADR 的「lane」** = **runtime lane**（中文写「**运行车道**」，避免与 ADR-0027 的「车道」撞字），
  专指 §3 定义的、带文件清单与写者归属的写工作区。
- ADR-0024 的 `Lane A–E` 与 ADR-0027 的「车道」**保持原样不动**，不重命名、不追溯改写
  （本仓禁回溯叙事）。
- 需要并列出现时，写「runtime lane（运行车道）」全称。

---

## 3. 决策

`[PROPOSAL]` GitGit 采用 runtime lane 作为**跨 runtime 版本管理的基本单位**，定义如下。

### 3.1 一条 runtime lane 是什么

一条 runtime lane 是**一个五元组**，缺一不可：

| 字段 | 含义 | 为什么必须有 |
| --- | --- | --- |
| `set` + `id` | 任务集名 + 主题 slug（1–3 词，禁序号） | 命名可被机械校验（exit 24 那类拒绝） |
| `owner` | **哪个 runtime 的哪个运行实例**持有写权 —— runtime 家族（平台原生 / Codex / Claude Code / Cursor / MiniMax）**加上**一个唯一的运行实例身份（run id / worktree 路径） | 这是「跨 runtime 版本管理」的落点；只记家族**强制不了**「一个写者」，见下方 `[FACT]` |
| `base` | base 分支 + **base SHA** | 版本管理的锚：一条 lane 的全部改动相对哪个版本 |
| `manifest` | 它声明要写的**文件清单** | 冲突在文件上相撞，不在分支名上 |
| `acceptance` | 验收条件 + 依赖 | 收敛时按依赖顺序合并 |

`[FACT]` `owner` **不能只记 runtime 家族**：同一个家族可以有两个并发运行（例如两个 Codex
运行、或两个平台原生 agent 运行），它们都匹配「Codex」或「平台原生」这一个值，
于是「检查 `owner`」这条判据对「一条 lane 同一时刻只有一个写者」**不产生任何约束**。
所以 `owner` 必须落到**唯一的运行实例**上（run id 或 worktree 路径），
并且**一条 lane 同一时刻只允许一个持有者**这件事要由**每条 lane 的锁 / 租约（lease）**来强制，
而不是由「值相等」来推断。

`[PROPOSAL]` 分支与 worktree 命名沿用 MAGOS 的可强制约定：
分支恰为 `agent/<set>/<id>`，worktree 目录名以 `-<set>-<id>` 结尾，
集成分支为 `agent/<set>/integration`。

### 3.2 版本管理语义（这是用户要的那部分）

`[PROPOSAL]`

1. **一条 lane 的「版本」= 它的 `base SHA` + 它相对 `base` 的改动集合。**
   `[FACT]` **两条 lane 完全可能共享同一个 base SHA** —— 并发任务从同一个集成起点出发是常态，
   所以「不共享 lane」**并不推出**「不共享 base」，本 ADR **不**声称 lane 分离本身提供版本隔离。
   真正成立的保证是下面三条，缺一条都不成立：
   - **每条 lane 有自己的 ref 与工作区**：分支恰为 `agent/<set>/<id>`，
     两条 lane 不会写同一个 ref（§3.1 的命名是强制的）。
   - **清单强制**：写到本 lane 声明清单之外的文件被服务端拒绝或标记（§3.3），
     因此「谁覆盖了谁」在**写入时**就被判出来，而不是等到合并。
   - **集成串行化 + 单次快进落地**（下条）。
2. **一个 set 的「版本」= 集成分支 `agent/<set>/integration` 的 tip。**
   `--converge` 按依赖顺序把各 lane 合进来；`--land` 再以**一次** `--ff-only`
   落到目标分支 —— 于是「多个 runtime 的成果」只以**一个**快进落地点进入主干。
3. **跨 runtime 的写者归属是显式的**：一条 lane 同一时刻只有一个**写者实例**
   （runtime 家族 + 唯一运行实例身份，见 §3.1）；转移所有权必须显式记录
   （`SKILL.md` 不变量 3），并由**每条 lane 的锁 / 租约**强制，而不是由值相等推断。
4. **未知不等于安全**：读不到 `base`、目标歧义、claim 读不动 ⇒ **拒绝**，不猜。

### 3.3 强制点放在哪里（本 ADR 最重要的判断）

`[FACT]` MAGOS 的强制靠三层：契约（仅建议）、宿主钩子、git backstop 钩子。
**而本次重打包的 MiniMax 适配包明确不带 `hooks/`、不带 MCP**（`mcpServers: []`）
⇒ 在 MiniMax 侧**宿主钩子这一层不存在**，只剩契约层与需用户批准的 `arm` backstop。

`[INFERENCE]` 因此 **GitGit 不能把强制寄托在 MAGOS 的钩子上** —— 钩子是**每个宿主各自**的，
而 GitGit 要管的是**多个 runtime 同时**打同一个仓库。

`[PROPOSAL]` GitGit 的强制点放在**自己的服务端**，即 `receive-pack` 路径上：

- **未登记的分支创建**被拒（对应 MAGOS 的「No manifest, no lane」）。
- **写到 lane 清单之外**的推送被拒，或至少被标记为越界（对应「Modified 相对集成目标度量」）。
- **一条 lane 的写者锁 / 租约由服务端持有**：第二个写者实例（哪怕属于**同一个 runtime 家族**）
  对同一条 lane 的推送被拒 —— 这是 §3.1 里「`owner` 必须落到唯一运行实例」的**强制落点**；
  没有它，`owner` 只是一个记录字段，不产生任何约束。
- **受保护分支**（ADR-0027 的 C1）拒绝 agent 写入 —— MAGOS 已有 `protect` / `protect-show`
  这一对用户专属子命令，语义可直接对齐。
- **集成分支只接受串行写入**（不变量 7）。

`[INFERENCE]` 这比钩子强：钩子只在**装了钩子的那个宿主**上生效，
服务端拒绝则对**所有** runtime 一律生效 —— 这正是「跨 runtime」这个词的意义。

`[UNVERIFIED-FACT]` 上述服务端强制的**具体落点**（`src/repo/` 的哪一层、
与 ADR-0026 自写 `receive-pack` 的哪一段耦合）**未设计**；本 ADR 不设计。

---

## 4. 与既有需求的对应

`[PROPOSAL]` 建议在 `docs/requirements/` 增补下列条目（**本 ADR 不写需求文档正文**，
只给编号与一句话，落地时再展开）：

| 建议 ID | 一句话 | 挂在 |
| --- | --- | --- |
| LANE-REQ-001 | 一条 runtime lane 必须先登记文件清单，才能创建其分支或 worktree | AGT-REQ-005 |
| LANE-REQ-002 | 一条 lane 同一时刻只有一个**写者实例**（runtime 家族 + 唯一运行实例身份），由每条 lane 的锁 / 租约强制；所有权转移必须显式记录 | AGT-REQ-005、CDX-REQ-003 |
| LANE-REQ-003 | 每条 lane 记录 task / owner / base 分支 / base SHA / 依赖 / 验收条件 | AGT-REQ-003 |
| LANE-REQ-004 | 集成目标歧义、claim 不可读、守卫报错时**拒绝**，不得推断 | AGT-REQ-002 |
| LANE-REQ-005 | 拒绝只停掉**新** lane；既有 lane 不被停止、修改、合并、移动或通知 | AGT-REQ-005 |
| LANE-REQ-006 | 外部 agent（经 MCP）占 lane 时，与平台原生 agent 受**同一套**隔离与审批约束 | CDX-REQ-003、AGT-REQ-002 |
| LANE-REQ-007 | 集成分支 `agent/<set>/integration` 只接受串行写入；落地只以一次 `--ff-only` | AGT-REQ-002 |
| LANE-REQ-008 | lane 命名必须是主题 slug，分支恰为 `agent/<set>/<id>`，其它拼写被拒 | — |
| LANE-REQ-009 | 越界写入（清单之外）被服务端拒绝或标记，不依赖宿主钩子 | AGT-REQ-005 |

`[PROPOSAL]` 优先级建议：001 / 002 / 004 / 009 为 **P0**（没有它们「跨 runtime 不互相覆盖」
这句话不成立）；其余 P1。**这是建议，不是已决**（见 §7 Q4）。

---

## 5. 代价

`[INFERENCE]`

- 这**不是**「加一个字段」，而是给 GitGit 加**一个强制面**：服务端要在 `receive-pack`
  上读 claim、比对清单、判越界。ADR-0026 正在把 `receive-pack` 自写出来
  —— 两者**会耦合**，顺序上应当等 G4 的 `receive-pack` 稳定后再落 lane 强制。
- 清单登记本身有**误报/漏报**成本：MAGOS 原文就写明
  「Over-declaring blocks others; under-declaring hides your lane from them」，
  且「A clean verdict … never proves that two lanes are independent」。
  ⇒ **绿灯不等于安全**，本仓已有同类教训（覆盖率虚高）。
- 命名约束会**拒绝**本仓现有习惯里可能存在的 `l1` / `lane-2` 式分支名。
  现有分支**不追溯改名**（禁回溯叙事），约束只对**新** lane 生效。

---

## 6. 非目标（本 ADR 明确不做）

`[PROPOSAL]`

- **不动代码**。不新增 crate（0 新 crate 约束）、不改 `src/`、不碰
  `scripts/regression-baseline.json` 契约。
- **不实现** claim / converge / land / release。ADR-0027 的 C0（身份与权限）
  尚未落地，lane 的 `owner` 字段需要「谁」—— 依赖 C0。
- **不引入** MAGOS 的 `hooks/` 与 Codex MCP（`magos_open_lane`）进 MiniMax 包。
- **不重命名** ADR-0024 的 `Lane A–E` 与 ADR-0027 的「车道」。

---

## 7. 未决问题

- **Q1 —— 已决（2026-12-11）**：「不同 runtime」**只**指代理运行时（§1.1），
  不含 GitGit 自身的 server / desktop / CLI。理由见 §1.1 末尾的决策条目。
  因此 §3.2 不重写。
- **Q2 —— 未决**：lane 的 `owner` 依赖 ADR-0027 的 **C0 身份与权限**，而 C0 未开工
  （ADR-0027 §5 自述「车道没有一条开工」）。lane 强制是**等 C0**，还是先做
  「无身份的 lane」（只校验清单与 base，不校验 owner）？
  `[PROPOSAL]` **推荐默认：先做无身份的 lane** —— §1.2 的缺口是「谁在什么范围内写」
  的可强制记录，其中「范围」那一半**不需要身份即可强制**；等 C0 才动手，
  等于让缺口在整个 C0 周期里敞开。落地时可推翻。
- **Q3 —— 未决**：强制点是**只做服务端**（§3.3），还是同时保留「装了 MAGOS 钩子的宿主
  在本地就先拒」这层双保险？
  `[PROPOSAL]` **推荐默认：服务端是唯一的正确性依赖**；宿主侧只作**可选的本地预检**，
  不作为「这条推送是否合法」的判据 —— 因为钩子只在装了它的宿主上生效，
  而 §3.3 要的正是「对所有 runtime 一律生效」。
- **Q4 —— 未决**：需求条目（§4）是否按建议的编号 `LANE-REQ-*` 与 P0/P1 划分入库？
  `[PROPOSAL]` **推荐默认：按建议入库**，但由写需求文档的那条车道决定，本 ADR 不代劳。

---

## 8. 证据台账

`[FACT]` 本 ADR 的 MAGOS 侧断言全部来自上游 **v1.1.4** 原文，可用下列命令复核：

```powershell
git -C 'D:\MAGOS' show v1.1.4:references/lane-split.md
git -C 'D:\MAGOS' show v1.1.4:SKILL.md
git -C 'D:\MAGOS' rev-parse v1.1.4     # 54bfe0c3f18fbb5d63a579d8b17c22bb00788647
```

`[FACT]` 同一份 v1.1.4 已作为 MiniMax 适配包装进本机插件目录，守卫自报版本与哈希：

```powershell
python 'C:\Users\leo19\.minimax\plugins\magos\scripts\magos_guard.py' version
# magos_guard 1.1.4
# sha256 381639ec3ed329d4c00d26938094e421204811c32908ce1ea0b467cbda5aa279
```

`[FACT]` GitGit 侧断言来自 `origin/main`（不是陈旧的本地 main），复核于 2026-12-11、
`origin/main` = `37c3912`：

```powershell
git -C 'D:\GitGit' ls-tree --name-only origin/main docs/adr/          # 到 0028
git -C 'D:\GitGit' grep -n -i 'runtime' origin/main -- docs src       # §28 / §29
git -C 'D:\GitGit' grep -n -i -E 'lane|车道' origin/main -- src docs   # ADR-0024 / 0027 占用
git -C 'D:\GitGit' grep -n -i -E 'workspace.?isolation|isolated|scope.?isolation|AGT-REQ-005' origin/main -- src   # 0 命中
```

`[FACT]` 本 ADR **未实测**任何代码行为 —— 它是设计文档，不含实现断言。
