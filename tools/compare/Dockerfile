# The one image both ends of every comparison run in: Ubuntu 24.04, OpenSSH,
# and each rival from its official release at a pinned version, checked
# against a pinned SHA-256 where the project publishes one.
#
# mosh-rs is not in the image: run.py mounts the build under test read-only
# at /opt/mosh-rs. The report header prints the versions the programs
# themselves report, so it always shows what really ran.

FROM rust:1.99.0-bookworm AS koh
RUN cargo install koh --version 0.21.1 --locked --root /out

FROM ubuntu:24.04
ARG TARGETARCH
ARG TSSH=0.1.29
ARG TSSHD=0.1.11
ARG OSEWA=0.1.9
ARG ET=7.1.1-noble1

RUN apt-get update && apt-get install -y --no-install-recommends \
      openssh-server openssh-client mosh=1.4.0* tmux python3 ca-certificates \
      curl iproute2 iputils-ping procps gzip less libutempter0 \
 && rm -f /etc/ssh/ssh_host_* && mkdir -p /run/sshd

# Eternal Terminal: the project's own Ubuntu PPA, as its README says.
RUN apt-get install -y --no-install-recommends software-properties-common gpg-agent \
 && add-apt-repository -y ppa:jgmath2000/et \
 && apt-get install -y --no-install-recommends et=${ET} \
 && apt-get purge -y --auto-remove software-properties-common gpg-agent

# tssh and tsshd: GitHub release tarballs.
RUN set -eu; case "$TARGETARCH" in \
      arm64) a=aarch64; \
        s1=a9e2b3586cd7bbcce745be5bdfbe52d50a14cdc763aa7197f31c143f743b5ac1; \
        s2=68579ca5493e66a45adcb93a89883d8dcd22a038383073bc1a92cf3a2527a483;; \
      amd64) a=x86_64; \
        s1=638a19d07798623dcb841fdf607f3440e4cb9d963150e9ad2dee92c8b91a198b; \
        s2=ccc158d72dbcca047bd2f67c640f71fc3b9ec136f2cd6c228234d97f6bafd0fa;; \
    esac; \
    mkdir /tmp/t; cd /tmp/t; \
    curl -fsSLO "https://github.com/trzsz/trzsz-ssh/releases/download/v$TSSH/tssh_${TSSH}_linux_$a.tar.gz"; \
    curl -fsSLO "https://github.com/trzsz/tsshd/releases/download/v$TSSHD/tsshd_${TSSHD}_linux_$a.tar.gz"; \
    echo "$s1  tssh_${TSSH}_linux_$a.tar.gz" | sha256sum -c; \
    echo "$s2  tsshd_${TSSHD}_linux_$a.tar.gz" | sha256sum -c; \
    for f in *.tar.gz; do tar xzf "$f"; done; \
    install -m755 */tssh */tsshd /usr/bin/; cd /; rm -rf /tmp/t

# osewa: the GitHub release binary that its install.sh downloads. Not on PATH:
# `osewa login` is what installs it on the server.
RUN set -eu; case "$TARGETARCH" in \
      arm64) s=f24e56717137de202e8fe577a72a1654ddd9f782f969a24df1d2d9c33ab31a3b;; \
      amd64) s=c11a96b378621d0db5ae8bcde38ccbdd0c9c8ba05a706bed0ba5bc79fd6bb012;; \
    esac; \
    curl -fsSL "https://github.com/rjyo/osewa/releases/download/v$OSEWA/osewa-linux-$TARGETARCH.gz" -o /tmp/o.gz; \
    echo "$s  /tmp/o.gz" | sha256sum -c; \
    mkdir /opt/osewa; gzip -dc /tmp/o.gz >/opt/osewa/osewa; chmod 755 /opt/osewa/osewa; rm /tmp/o.gz

# koh: crates.io, built above.
COPY --from=koh /out/bin/koh /usr/local/bin/koh

# One ordinary user on both ends. Its ssh key is made when a container
# starts and disappears with it; there are no real credentials in here.
# '*' is "no password"; the default '!' means a locked account to sshd.
RUN useradd -m -s /bin/bash -p '*' bench
ENV LANG=C.UTF-8 LC_ALL=C.UTF-8 ET_NO_TELEMETRY=1
