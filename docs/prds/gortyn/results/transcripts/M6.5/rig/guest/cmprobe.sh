# gortyn/6.5 rig probe: where can OpenSSH's ControlMaster live? Its master binds a socket at a temp
# name and link()s it to the ControlPath; virtio-fs refused that link (EBADF). No login here.
. /workspace/lib.sh
log "### cmprobe begin wall=$(gwall)"
mount | grep -E ' on /(dev/shm|run|tmp|var/tmp|harness|workspace)( |/)' | tee -a "$LOG"
for d in /dev/shm /run /run/user /var/tmp /tmp /harness/ssh /workspace; do
  node -e '
    const net = require("net"), fs = require("fs"), d = process.argv[1];
    try { fs.mkdirSync(d + "/cmp", { recursive: true }); } catch (e) { console.log(d + ": mkdir " + e.code); process.exit(0); }
    const t = d + "/cmp/s.tmp", f = d + "/cmp/s";
    const s = net.createServer().listen(t, () => {
      try { fs.linkSync(t, f); console.log(d + ": listen ok, link ok"); fs.unlinkSync(f); }
      catch (e) { console.log(d + ": listen ok, link FAILED " + e.code); }
      s.close(); try { fs.unlinkSync(t); } catch (e) {} try { fs.rmdirSync(d + "/cmp"); } catch (e) {}
    });
    s.on("error", e => { console.log(d + ": listen FAILED " + e.code); process.exit(0); });' "$d" 2>&1 | tee -a "$LOG"
done
log "### cmprobe end wall=$(gwall)"
