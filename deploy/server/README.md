# 在自己的机器上部署 GitGit

一台机器、一条命令：Git 服务、控制台、接口都在同一个端口。机器上需要先有 `git`。

> 服务端安装包从 **v0.4.0** 起随发布页提供。更早的版本请用下面的 Docker 方式，它从源码构建。

## Linux

```bash
curl -fsSL https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.sh | sudo sh
```

装成 systemd 服务，用专门的 `gitgit` 用户运行，开机自动启动。没有管理员权限时去掉 `sudo`，就只为当前用户安装。

## macOS

```bash
curl -fsSL https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.sh | sh
```

## Windows（PowerShell）

```powershell
irm https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.ps1 | iex
```

用管理员身份运行时随开机启动，否则在登录时启动。

## Docker

```bash
git clone https://github.com/UlyssesLeoLee/GitGit.git && cd GitGit
echo "GITGIT_ADMIN_PASS=$(openssl rand -hex 16)" > .env     # 管理员密码
docker compose up -d --build
```

第一次构建要编译整个服务端，需要几分钟。

## 装好之后

脚本最后会显示控制台地址、管理员 `admin` 和随机生成的密码。密码保存在设置文件里，只有管理员能读。

```bash
sudo gitgit init-repo demo                  # 建仓库；也可以在控制台里建
sudo gitgit user add alice
sudo gitgit access grant demo alice developer
sudo gitgit token create alice laptop --scopes write_repository
git clone http://alice@服务器:8080/repos/demo.git          # 密码填令牌
```

| | 系统安装（Linux + sudo） | 单用户安装（Linux、macOS） | Windows |
|---|---|---|---|
| 命令 | `sudo gitgit` | `~/.local/bin/gitgit` | `%LOCALAPPDATA%\GitGitServer\gitgit.cmd` |
| 设置 | `/etc/gitgit/gitgit.env` | `~/.config/gitgit/gitgit.env` | `%LOCALAPPDATA%\GitGitServer\gitgit.env` |
| 数据 | `/var/lib/gitgit` | `~/.local/share/gitgit/data` | `%LOCALAPPDATA%\GitGitServer\data` |

Docker 里用 `docker compose exec gitgit gitgit …`，数据在卷 `gitgit-data` 里。

## 让别人也能访问

默认只有本机能打开。开放到局域网：

```bash
curl -fsSL https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.sh | sudo sh -s -- --bind 0.0.0.0:8080
```

```powershell
& ([scriptblock]::Create((irm https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.ps1))) -Bind 0.0.0.0:8080
```

Docker 在 `.env` 里加一行 `GITGIT_PUBLISH=8080`，再执行 `docker compose up -d`。防火墙要放行这个端口。

**经过公网时一定要加 HTTPS**，否则密码和令牌是明文传输的。GitGit 继续只监听本机，前面放一个反向代理，例如 [Caddy](https://caddyserver.com)，证书会自动申请：

```caddyfile
git.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

用别的代理时，要传原来的 `Host` 和 `X-Forwarded-Proto`，并放开请求体大小限制，否则大文件推送会失败。

## 升级、备份、卸载

- **升级**：再运行一次安装命令。数据和设置不变；新版本如果启动不了，会自动换回旧版本。Docker 用 `git pull && docker compose up -d --build`。
- **备份**：停掉服务，复制整个数据目录和设置文件。大文件和文件锁也在数据目录里。
- **卸载**：`install.sh` 加 `--uninstall`，`install.ps1` 加 `-Uninstall`。只删程序，数据和设置会留下。

安装脚本会核对下载文件的 SHA-256。指定版本用 `--version v0.4.0` 或 `-Version v0.4.0`；内网可以把发布页的文件放到自己的服务器，用环境变量 `GITGIT_DOWNLOAD_URL` 指过去（配合 `sudo` 时写成 `sudo env GITGIT_DOWNLOAD_URL=… sh`）。
