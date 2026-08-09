#!/bin/sh
# Runs INSIDE the pre-8.9 container: bridge the agent socket out to the tap on
# the host, stand up a container-local sshd, and drive the same transport and
# SSHSIG cases the native legs cover — with the 8.4 client built by the image.
#
# The container-local sshd is a modern one; only the CLIENT version is under
# test, since session-bind and the hostbound method are both client behaviours.
set -eu

: "${TAP_PORT:?TAP_PORT is required}"

# A unix socket does not survive a Docker Desktop bind mount, so the tap is
# reached over loopback TCP and re-presented here as a socket the client uses.
socat UNIX-LISTEN:/tmp/agent.sock,fork,mode=600 TCP:host.docker.internal:"$TAP_PORT" &
sleep 1

mkdir -p /root/.ssh /run/sshd
chmod 700 /root/.ssh
cp /survey/id_survey.pub /root/.ssh/authorized_keys
chmod 600 /root/.ssh/authorized_keys

ssh-keygen -q -t ed25519 -N '' -f /etc/ssh/host_survey
cat > /etc/ssh/sshd_survey <<EOF
Port 2222
ListenAddress 127.0.0.1
HostKey /etc/ssh/host_survey
PermitRootLogin prohibit-password
PasswordAuthentication no
UsePAM no
StrictModes no
LogLevel VERBOSE
EOF
/usr/sbin/sshd -f /etc/ssh/sshd_survey

echo "container client under test: $(ssh-old -V 2>&1)"
echo "container sshd: $(/usr/sbin/sshd -V 2>&1 | head -1)"

export SSH_AUTH_SOCK=/tmp/agent.sock
ssh-old -o IdentityAgent=/tmp/agent.sock \
    -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
    -p 2222 -T root@127.0.0.1 'echo REMOTE_OK'

# The SSHSIG control case. The modern ssh-keygen produces it; the namespace
# matches the native git-sshsig leg so the two rows compare directly.
echo survey-payload > /tmp/payload
ssh-keygen -Y sign -f /survey/id_survey.pub -n git /tmp/payload >/dev/null 2>&1 \
  || echo "container: ssh-keygen -Y sign unavailable/failed (recorded)"
