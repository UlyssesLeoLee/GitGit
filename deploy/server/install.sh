#!/bin/sh
# Install, upgrade or remove a GitGit server on Linux or macOS.
#
#   curl -fsSL https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.sh | sh
#
# With sudo on Linux it becomes a system service, without it a service of the
# user who runs it. Running it again upgrades; data and settings stay.
set -eu

REPO=UlyssesLeoLee/GitGit

usage() {
    cat <<'TEXT'
Usage: install.sh [options]        (piped: curl ... | sh -s -- [options])

  --bind ADDRESS:PORT   where to listen (default 127.0.0.1:8080, this computer
                        only; 0.0.0.0:8080 is every network it is on)
  --version vX.Y.Z      a release other than the newest
  --no-service          install the files only, start nothing
  --uninstall           remove the program; repositories and settings stay
  --help                this text

GITGIT_DOWNLOAD_URL replaces the address the files are downloaded from.
TEXT
}

say() { printf '%s\n' "$*"; }
die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}
has() { command -v "$1" >/dev/null 2>&1; }

parse() {
    bind=''
    version=''
    service=yes
    action=install
    while [ $# -gt 0 ]; do
        case $1 in
            --bind | --version)
                [ $# -ge 2 ] || die "$1 needs a value"
                if [ "$1" = --bind ]; then bind=$2; else version=$2; fi
                shift
                ;;
            --no-service) service=no ;;
            --uninstall) action=uninstall ;;
            --help | -h)
                usage
                exit 0
                ;;
            *) die "unknown option $1 (see --help)" ;;
        esac
        shift
    done
    # It goes into a file a shell reads.
    if [ -n "$bind" ]; then
        printf '%s\n' "$bind" | tr '\n' ' ' |
            grep -Eq '^(\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9._-]+):[0-9]+ $' ||
            die "--bind needs an address and a port, as in 0.0.0.0:8080"
    fi
    case $version in *[!A-Za-z0-9.-]*) die "not a version: $version" ;; esac
}

detect() {
    case $(uname -s) in
        Linux) os=unknown-linux-musl ;;
        Darwin) os=apple-darwin ;;
        *) die "this script is for Linux and macOS; on Windows use install.ps1" ;;
    esac
    case $(uname -m) in
        x86_64 | amd64) arch=x86_64 ;;
        arm64 | aarch64) arch=aarch64 ;;
        *) die "there is no build for $(uname -m); use Docker or build from source" ;;
    esac
    root=no
    if [ "$(id -u)" = 0 ]; then
        [ "$os" = apple-darwin ] && die "on macOS run this without sudo"
        root=yes
    fi
    if [ "$root" = yes ]; then
        app=/opt/gitgit
        conf=/etc/gitgit/gitgit.env
        data=/var/lib/gitgit
        cmd=/usr/local/bin/gitgit
        unit=/etc/systemd/system/gitgit.service
    else
        app=$HOME/.local/share/gitgit/app
        conf=$HOME/.config/gitgit/gitgit.env
        data=$HOME/.local/share/gitgit/data
        cmd=$HOME/.local/bin/gitgit
        unit=$HOME/.config/systemd/user/gitgit.service
    fi
    case $app$conf$data in *[\"\\\$\`]*) die "the home directory has a character this script cannot handle" ;; esac
    # Which program keeps the server running.
    if [ "$os" = apple-darwin ]; then
        manager=launchd
        unit=$HOME/Library/LaunchAgents/io.gitgit.server.plist
    elif [ "$root" = yes ] && [ -d /run/systemd/system ]; then
        manager=systemd
    elif has systemctl && systemctl --user show-environment >/dev/null 2>&1; then
        manager=systemd
    else
        manager=none
    fi
}

sysctl_() { if [ "$root" = yes ]; then systemctl "$@"; else systemctl --user "$@"; fi; }

stop_service() {
    [ -f "$unit" ] || return 0
    case $manager in
        systemd) sysctl_ stop gitgit 2>/dev/null || true ;;
        launchd) launchctl bootout "gui/$(id -u)/io.gitgit.server" 2>/dev/null || true ;;
    esac
}

start_service() {
    case $manager in
        systemd)
            sysctl_ daemon-reload
            sysctl_ enable gitgit >/dev/null 2>&1
            sysctl_ restart gitgit
            ;;
        launchd)
            # The old one may take a moment to go.
            for _ in 1 2 3 4 5; do
                launchctl bootstrap "gui/$(id -u)" "$unit" 2>/dev/null && return 0
                sleep 1
            done
            launchctl bootstrap "gui/$(id -u)" "$unit"
            ;;
    esac
}

uninstall() {
    stop_service
    if [ "$manager" = systemd ] && [ -f "$unit" ]; then sysctl_ disable gitgit >/dev/null 2>&1 || true; fi
    rm -f "$unit" "$cmd"
    rm -rf "$app" "$app.new" "$app.old"
    if [ "$manager" = systemd ]; then sysctl_ daemon-reload; fi
    say "GitGit is removed. Still there, to keep or to delete yourself:"
    say "  repositories and accounts  $data"
    say "  settings                   $conf"
}

check_git() {
    git --version >/dev/null 2>&1 && return 0
    if has apt-get; then hint='apt-get install git'
    elif has dnf; then hint='dnf install git'
    elif has yum; then hint='yum install git'
    elif has zypper; then hint='zypper install git'
    elif has pacman; then hint='pacman -S git'
    elif has apk; then hint='apk add git'
    elif [ "$os" = apple-darwin ]; then hint='xcode-select --install'
    else hint='see https://git-scm.com/downloads'; fi
    die "GitGit needs git. Install it first: $hint"
}

digest() {
    if has sha256sum; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

download() {
    has curl || die "curl is needed to download GitGit"
    file=gitgit-server-$arch-$os.tar.gz
    if [ -n "${GITGIT_DOWNLOAD_URL:-}" ]; then from=${GITGIT_DOWNLOAD_URL%/}
    elif [ -n "$version" ]; then from=https://github.com/$REPO/releases/download/$version
    else from=https://github.com/$REPO/releases/latest/download; fi
    say "Downloading $from/$file"
    curl -fL --retry 3 --progress-bar -o "$tmp/$file" "$from/$file" ||
        die "the download failed; a release before 0.4.0 has no server package"
    curl -fsSL --retry 3 -o "$tmp/sums" "$from/gitgit-server-SHA256SUMS" ||
        die "the checksums could not be downloaded"
    want=$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$tmp/sums")
    [ -n "$want" ] && [ "$(digest "$tmp/$file")" = "$want" ] ||
        die "the download is damaged or was changed: its checksum is wrong"
}

setting() { sed -n "s/^$1=\"\(.*\)\"\$/\1/p" "$conf" | tail -1; }

configure() {
    first=no
    mkdir -p "$(dirname "$conf")" "$data/repos" "$data/vault" "$(dirname "$cmd")" "$(dirname "$unit")"
    if [ ! -f "$conf" ]; then
        first=yes
        password=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
        [ ${#password} = 32 ] || die "could not make a password"
        (
            umask 077
            cat >"$conf" <<TEXT
# Settings of the GitGit server. Restart it after a change.
GITGIT_BIND="${bind:-127.0.0.1:8080}"
GITGIT_REPOS_DIR="$data/repos"
GITGIT_VAULT_FILE_ROOT="$data/vault"
GITGIT_CONSOLE_DIR="$app/console"
GITGIT_ADMIN_USER="admin"
GITGIT_ADMIN_PASS="$password"
TEXT
        )
    elif [ -n "$bind" ]; then
        # In place, so that owner and mode stay.
        sed "s/^GITGIT_BIND=.*/GITGIT_BIND=\"$bind\"/" "$conf" >"$tmp/conf"
        cat "$tmp/conf" >"$conf"
    fi
    bind=$(setting GITGIT_BIND)
    run="exec \"$app/bin/gitgit\" \"\$@\""
    if [ "$root" = yes ]; then
        id gitgit >/dev/null 2>&1 ||
            useradd --system --user-group --home-dir "$data" --shell /usr/sbin/nologin gitgit
        chown gitgit:gitgit "$data" "$data/repos" "$data/vault"
        chmod 750 "$data"
        chown root:gitgit "$conf"
        chmod 640 "$conf"
        # Everything below $data belongs to the service, also what root adds
        # on the command line.
        run="export HOME=\"$data\"
cd \"$data\"
[ \"\$(id -u)\" = 0 ] || { echo 'gitgit: use sudo' >&2; exit 1; }
exec runuser -u gitgit -- \"$app/bin/gitgit\" \"\$@\""
        # The settings are not for everybody, so root is asked for first.
        guard="[ -r \"$conf\" ] || { echo 'gitgit: use sudo' >&2; exit 1; }"
    else
        guard=:
    fi
    cat >"$cmd" <<TEXT
#!/bin/sh
# Written by the GitGit installer: the program with the server's settings.
$guard
set -a
. "$conf"
set +a
$run
TEXT
    chmod 755 "$cmd"
}

write_unit() {
    case $manager in
        systemd)
            if [ "$root" = yes ]; then
                own="User=gitgit
Environment=\"HOME=$data\"
ProtectSystem=full
ProtectHome=yes
PrivateTmp=yes
NoNewPrivileges=yes
UMask=0027"
                target=multi-user.target
            else
                own=UMask=0077
                target=default.target
            fi
            cat >"$unit" <<TEXT
# Written by the GitGit installer.
[Unit]
Description=GitGit server
After=network-online.target
Wants=network-online.target

[Service]
EnvironmentFile=$conf
WorkingDirectory=$data
ExecStart="$app/bin/gitgit" serve
Restart=on-failure
# At the usual tenth of a second systemd soon gives up for good.
RestartSec=2
$own

[Install]
WantedBy=$target
TEXT
            ;;
        launchd)
            cat >"$unit" <<TEXT
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>io.gitgit.server</string>
<key>ProgramArguments</key><array><string>$cmd</string><string>serve</string></array>
<key>WorkingDirectory</key><string>$data</string>
<key>EnvironmentVariables</key><dict><key>PATH</key><string>$PATH</string></dict>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
<key>StandardOutPath</key><string>$data/server.log</string>
<key>StandardErrorPath</key><string>$data/server.log</string>
</dict></plist>
TEXT
            ;;
    esac
}

address() {
    port=${bind##*:}
    case ${bind%:*} in
        0.0.0.0) say "http://127.0.0.1:$port" ;;
        '[::]') say "http://[::1]:$port" ;;
        *) say "http://$bind" ;;
    esac
}

healthy() {
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
        curl -fsS --noproxy '*' -m 5 "$(address)/api/health" >/dev/null 2>&1 && return 0
        sleep 1
    done
    return 1
}

logs() {
    if [ "$manager" = launchd ]; then say "tail $data/server.log"
    elif [ "$root" = yes ]; then say "journalctl -u gitgit"
    else say "journalctl --user -u gitgit"; fi
}

install() {
    check_git
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' INT TERM
    download
    # Beside the final place, so that the change is one rename.
    rm -rf "$app.new" "$app.old"
    mkdir -p "$app.new"
    tar -xzf "$tmp/$file" -C "$app.new" --strip-components=1
    "$app.new/bin/gitgit" --version >/dev/null || die "the program does not run on this computer"
    configure
    stop_service
    [ -d "$app" ] && mv "$app" "$app.old"
    mv "$app.new" "$app"
    has restorecon && restorecon -R "$app" 2>/dev/null

    if [ "$service" = no ] || [ "$manager" = none ]; then
        rm -rf "$app.old"
        say "GitGit is installed. Nothing starts it for you; run: $cmd serve"
    else
        write_unit
        start_service
        if ! healthy; then
            if [ -d "$app.old" ]; then
                stop_service
                rm -rf "$app"
                mv "$app.old" "$app"
                start_service
                healthy || die "neither the new version nor the old one starts; see: $(logs)"
                die "the new version did not start, so the old one is back; see: $(logs)"
            fi
            die "GitGit did not start on $bind; see: $(logs)"
        fi
        rm -rf "$app.old"
        say "$("$app/bin/gitgit" --version) is running."
        if [ "$manager" = systemd ] && [ "$root" = no ]; then
            loginctl enable-linger "$(id -un)" >/dev/null 2>&1 ||
                say "It stops when you log out. To keep it: sudo loginctl enable-linger $(id -un)"
        fi
    fi
    say ''
    say "  Console    $(address)"
    if [ "$first" = yes ]; then
        say "  User       admin"
        say "  Password   $password"
    fi
    say "  Settings   $conf"
    say "  Data       $data   (back this up)"
    say "  Commands   ${cmd} --help"
    case $bind in
        127.* | localhost:* | '[::1]'*) say '
Only this computer can reach it. For others, run this again with
--bind 0.0.0.0:8080, and put HTTPS in front of it on an untrusted network.' ;;
    esac
}

main() {
    parse "$@"
    detect
    if [ "$action" = uninstall ]; then uninstall; else install; fi
}

# The last line, so that half a download does nothing.
main "$@"
