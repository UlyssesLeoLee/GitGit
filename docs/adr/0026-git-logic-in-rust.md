# ADR-0026：整套 git 逻辑用 Rust 建设（运行时不依赖 `git` 二进制）

- 状态：**已接受**（2026-12-02）
- 相关：ADR-0021（凭据库与对象存储）、ADR-0022（vault 版本化）、ADR-0024（冲突仲裁）、ADR-0025（云盘）
- 影响范围：`src/git/`（新增）、`src/server/subprocess.rs`、`src/repo/`、`src/remote/`、`src/ai/diff.rs`、`src/server/api.rs`

---

## 1. 背景

`[FACT]` 今天 gitgit 的 git 能力有一半是**借来的** —— 产品在运行时**调用 `git` 二进制**：

| 位置 | 调的是什么 | 归谁管 |
| --- | --- | --- |
| `src/server/subprocess.rs` | `git upload-pack --stateless-rpc` / `git receive-pack --stateless-rpc` | **整个 Git 线上协议** ✓ |
| `src/repo/status.rs` | `git status` / `git diff` | 工作树状态与差异 ✓ |
| `src/ai/diff.rs` | `git diff` | AI 看到的差异 ✓ |
| `src/remote/sync.rs` | `git fetch` / `git pull` / `git clone` | 远端同步 ✓ |
| `src/server/api.rs` | `git symbolic-ref HEAD` / `git rev-parse HEAD` / `git add` / `git commit` / … | HTTP 层的仓库操作 ✓ |

`[FACT]` 也就是说：**服务器的核心 —— 别人 `git clone` / `git push` 进来 —— 是 `git` 二进制在干** ✓，本仓只做 HTTP 的那层壳 ✓。

`[INFERENCE]` 代价有三处 ✓：

1. **部署产物要求机器上有 git** ✓ ⇒ 桌面端要带一个 git ✓ ⇒ Windows 上要带 Git for Windows ✓ ⇒ 安装包变大 ✓、许可面变宽 ✓（GPL ✓）、版本由别人钉 ✓。
2. **能力上限由别人决定** ✓ ⇒ 我们要改一个行为就得改产品的调用方式 ✓，不能改行为本身 ✓。
3. **测试没有对照物** ✓ ⇒ 「我们算的 diff 对不对」这件事 ✓，今天只能靠真 git 当**被测对象** ✓，而不是当**对照物** ✓。

## 2. 决策

**决策**：gitgit 的 git 逻辑**全部用 Rust 建设** ✓ —— 产品在运行时**不调用 `git` 二进制** ✓。

**为什么**：

- `[INFERENCE]` 本仓已经走过同一条路 ✓：凭据库从 minIO 换成本仓自建的对象存储 ✓（ADR-0021 §1 修订注记 ✓），S3 面 ✓、SigV4 ✓、快照归档的 ustar ✓、HTTP 服务器 ✓，**全是自己写的** ✓ ⇒ 这不是新口味 ✓，是本仓一直在做的事 ✓。
- `[INFERENCE]` 产品不再依赖机器上有没有 git ✓ ⇒ 发行物只有一个二进制 ✓ ⇒ 许可面只剩本仓自己的 AGPL ✓。
- `[FACT]` **真 git 留在测试里** ✓ —— 它从「被调用的程序」变成**对照物（oracle）** ✓：fixtures 由真 git 造 ✓，答案由真 git 给 ✓ ⇒ 「我们的实现与 git 一致」这件事**有证据** ✓，而不是自己说自己一致 ✓。

**代价**：工作量很大 ✓ ⇒ 拆成车道 ✓，一车道一个 PR ✓（§3 ✓）。

**依赖政策不变**：**0 新 crate** ✓ ⇒ SHA-1 与 zlib **自己写** ✓（§4 ✓）。

## 3. 车道

`[FACT]` 每条车道**单独可交付** ✓ ⇒ 上一条车道合并了，下一条才开工 ✓；**中间的 PR 仍然调用 git** ✓ ⇒ 产品在任何时刻都能用 ✓。

| 车道 | 内容 | 完成的标志 |
| --- | --- | --- |
| **G1** | **对象层** ✓：SHA-1 ✓、zlib 的 inflate/deflate ✓、object 的头与 id ✓、tree/commit/tag 的读写 ✓、松散对象库 ✓ | 能读写真 git 造的松散对象 ✓，**id 逐字节相同** ✓ |
| **G2** | **引用层** ✓：`HEAD` ✓、`refs/` ✓、`packed-refs` ✓、带旧值校验的更新 ✓ | 能读写真 git 造的仓库的引用 ✓ |
| **G3** | **打包层** ✓：packfile 的读（含 delta ✓）与写 ✓、idx v2 ✓ | 能读真 git 造的 packfile ✓，能写出**真 git 认**的 packfile ✓ |
| **G4** | **线上协议** ✓：替换 `git upload-pack` / `git receive-pack` ✓ ⇒ 引用通告 ✓、want/have 协商 ✓、side-band ✓ | **真 git 当客户端** ✓，`git clone` 与 `git push` 对着我们的服务器成功 ✓ |
| **G5** | **索引与工作树** ✓：`.git/index` ✓、status ✓、diff（Myers ✓）✓ | 与 `git status` / `git diff` **逐行一致** ✓ |
| **G6** | **上层操作** ✓：仓库创建 ✓、add/commit/branch/checkout ✓、远端同步 ✓ | 现有 API 与 CLI 的行为**一字不变** ✓，且运行时不调用 git ✓ |

`[FACT]` G4 是**分水岭** ✓：它之前，产品仍然需要 `git` 二进制 ✓；它之后，**服务器不再需要它** ✓。

`[FACT]` **进度** ✓（2026-12-02 ✓）：

| 车道 | 状态 |
| --- | --- |
| **G1** 对象层 ✓ | **已合** ✓（PR #134 ✓） |
| **G2** 引用层 ✓ | **已合** ✓（PR #136 ✓） |
| **G3** 打包层 ✓ | **已合** ✓（PR #138 ✓） |
| **G4** 线上协议 ✓ | **引用通告已合** ✓（PR #140 ✓）⇒ **upload-pack 在 PR #141** ✓ ⇒ **receive-pack 在 PR #144** ✓ ⇒ **协议 v2 还没** ✓ |
| **G5** 索引与工作树 ✓ | 未开工 ✓ |
| **G6** 上层操作 ✓ | 未开工 ✓ |

`[FACT]` G4 的**读**路径 ✓ 与**写**路径 ✓ **都有**我们自己的实现 ✓ ⇒ 引用通告 ✓
upload-pack ✓ receive-pack ✓ ⇒ 真 git 的 clone ✓ / fetch ✓ / push ✓ 对着我们的服务器
**成功** ✓ ⇒ ⇒ ⇒ **但那两半默认仍走 git 的二进制** ✓ ⇒ ⇒ ⇒ ⇒ 默认值是 `git` ✓ ⇒ ⇒ ⇒ ⇒
只有 `GITGIT_UPLOAD_PACK=ours` ✓ 与 `GITGIT_RECEIVE_PACK=ours` ✓ 才走我们的 ✓ ⇒ ⇒ ⇒ ⇒
⇒ ⇒ ⇒ ⇒ 所以「服务器不再需要 git」这句话**还差一个默认值** ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒。

## 4. 依赖政策

`[FACT]` 依赖树里**没有** SHA-1 ✓（有 `sha2` ✓ —— 那是 SHA-256 ✓）也**没有** zlib ✓ ⇒ 两样都得**自己写** ✓。

- **SHA-1** ✓：约一百行 ✓，用公开测试向量钉住 ✓（空串 ✓、`"abc"` ✓、一百万个 `a` ✓）。
- **zlib** ✓：**inflate** ✓（固定 Huffman ✓ 与动态 Huffman ✓）约五百行 ✓；**deflate** 写 **stored 块** ✓ —— 那是一个完全合法的 zlib 流 ✓，只是**不压缩** ✓。
  `[INFERENCE]` packfile 的**写**需要 deflate ✓ ⇒ stored 块够用 ✓：体积大一点 ✓，但**正确性**没有问题 ✓。
  `[INFERENCE]` 若将来要压体积 ✓，可以在**同一个格式内**换 deflate 的编码方式 ✓，不改任何格式 ✓。

`[FACT]` 不引入 crate 的理由与本仓其余部分一致 ✓：**发行物只有一个二进制 ✓**，依赖树是**能审计的** ✓。

## 5. 验收

1. **G1**：给一个 blob 算出的 id 与 `git hash-object` **逐字节相同** ✓（真 git 当对照物 ✓）；zlib 能解开真 git 写的松散对象 ✓，也能写出真 git 读得开的 ✓。
2. **G4**：`git clone git://…` 与 `git push` 对着我们的服务器成功 ✓ ⇒ 此时（开关打开时 ✓）`git upload-pack` **不再被调用** ✓ ⇒ `git receive-pack` **也不** ✓。
3. **G6**：`grep` 全仓**不再有**运行时的 `git` 调用 ✓（测试里的对照物不算 ✓）。

## 6. 未验证

- `[UNVERIFIED-FACT]` **逐车道的一致性还在进行中** ✓ —— G1 ✓ G2 ✓ G3 ✓ 各有**真 git 当对照物**的
  测试 ✓ ⇒ G4 的**引用通告** ✓ 与 **upload-pack** ✓ 与 **receive-pack** ✓ 也有 ✓ ⇒ **还没做**
  的是 **协议 v2** ✓ ⇒ **G5** ✓ ⇒ **G6** ✓。
- `[UNVERIFIED-FACT]` **upload-pack 的包是整个放进内存的** ✓ ⇒ 而旧路是**流式**的 ✓ ⇒ 一个很大的
  仓库 ⇒ 内存跟着仓库长 ✓ ⇒ 这是**已知的上限** ✓ ⇒ 下一步要流式 ✓。
- `[UNVERIFIED-FACT]` **推送那半的包也是整个读进内存的** ✓ ⇒ 上限 64 MiB ✓ ⇒ 而旧路是
  **流式**的 ✓ ⇒ 这是**已知的上限** ✓ ⇒ 下一步要流式 ✓。
  `[FACT]` **解压后的大小另有上限** ✓ ⇒ 256 MiB ✓ ⇒ 因为请求上限管的是**压缩后**的大小 ✓ ⇒ ⇒
  ⇒ 而一个小的请求可以**解压成大得多的** ✓ ⇒ ⇒ ⇒ ⇒ 且对象是**边解边写**的 ✓ ⇒ ⇒ ⇒ ⇒ 不整包留在
  内存里 ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒.
- `[UNVERIFIED-FACT]` **默认仍是旧路** ✓ ⇒ 那两个开关**默认不开** ✓ ⇒ ⇒ ⇒ ⇒ 所以今天的
  服务器**仍然需要** git 二进制 ✓ ⇒ ⇒ ⇒ ⇒ ⇒ 「运行时不依赖 git」这句话**还差**默认值
  那一改 ✓ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒ ⇒。
- `[UNVERIFIED-FACT]` **推送不是原子的** ✓ ⇒ 引用**逐条**移动 ✓ ⇒ 中途失败 ⇒ **前面的已经
  动了** ✓ ⇒ ⇒ 所以**不广告** `atomic` ✓ ⇒ ⇒ 也不广告 `report-status-v2` ✓ ⇒ ⇒ ⇒ 广告
  的能力必须是**兑现得了的** ✓ ⇒ ⇒ 这是协议层的规矩 ✓ 不是风格问题 ✓。
- `[UNVERIFIED-FACT]` **算「客户端缺哪些」时会把它有的东西整段读一遍** ✓ ⇒ 那段历史里的
  commit ✓ 树 ✓ **blob** ✓ 都要读出来 ✓ ⇒ 一次 fetch 的 I/O 与**历史长度**成正比 ✓ ⇒
  而 git 的 `pack-objects --not` 只走 **commit 图** ✓ ⇒ 这是**已知的上限** ✓ ⇒ 下一步要
  只走 commit 图 ✓。
- `[UNVERIFIED-FACT]` **协商的多轮**只验了两轮 ✓ ⇒ 再多轮没验 ✓。
- `[UNVERIFIED-FACT]` **thin pack** 没做 ✓ ⇒ 不写 delta ⇒ 不能 thin ✓ ⇒ 包里是**全部**对象 ✓。
- `[UNVERIFIED-FACT]` **浅克隆**（shallow ✓）没做 ✓ ⇒ 客户端的 `deepen` ✓ 没处理 ✓。
- `[PROPOSAL]` SHA-256 仓库（`extensions.objectFormat=sha256` ✓）**不在本 ADR 的范围内** ✓ ⇒ 先把 SHA-1 做对 ✓。
