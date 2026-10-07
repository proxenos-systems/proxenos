# gortyn/6.5: GIT_SSH_COMMAND for every arm. Stamps each login's remote command (git-upload-pack =
# fetch-class, git-receive-pack = push) and execs the SAME `ssh -F /harness/ssh/config`.
printf '%s login start: %s\n' "$(date +%s.%N)" "$*" >> /workspace/out/ssh-logins.log
exec ssh -F /harness/ssh/config "$@"
