# The pre-8.9 OpenSSH client leg.
#
# OpenSSH 8.9 introduced BOTH `session-bind@openssh.com` and
# `publickey-hostbound-v00@openssh.com`. This image builds 8.4p1 from source so
# the survey can measure what a client without either feature actually sends,
# rather than asserting it from a changelog.
#
# Why from source rather than an old distro image: Docker Hub was unreachable
# from the survey host, and building the client is both reproducible and
# independent of any registry. `--without-openssl` is deliberate — it keeps 8.4
# building against a modern (OpenSSL 3.x) userland, and restricts the client to
# ed25519 + chacha20-poly1305, which is exactly what the rig's throwaway key and
# both sshds negotiate anyway.
#
# The base is whatever Debian image is already local; only the build toolchain
# matters. The trixie-slim base-image convention governs the SHIPPED sandbox
# images, not this throwaway build host.
ARG BASE=proxenos-dev:bookworm
FROM ${BASE}

ARG OPENSSH_VERSION=8.4p1

RUN apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends \
      build-essential zlib1g-dev wget ca-certificates openssh-server socat \
 && rm -rf /var/lib/apt/lists/*

RUN cd /tmp \
 && wget -q "https://cdn.openbsd.org/pub/OpenBSD/OpenSSH/portable/openssh-${OPENSSH_VERSION}.tar.gz" \
 && tar xzf "openssh-${OPENSSH_VERSION}.tar.gz" \
 && cd "openssh-${OPENSSH_VERSION}" \
 && ./configure --without-openssl --without-pam --prefix=/opt/ssh-old >/dev/null \
 && make -j"$(nproc)" ssh >/dev/null \
 && install -m 755 ssh /usr/local/bin/ssh-old \
 && cd /tmp && rm -rf "openssh-${OPENSSH_VERSION}" "openssh-${OPENSSH_VERSION}.tar.gz"

COPY leg.sh /survey/leg.sh
RUN chmod +x /survey/leg.sh
ENTRYPOINT ["/survey/leg.sh"]
