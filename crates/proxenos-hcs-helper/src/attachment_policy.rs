// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helper's disk-attachment check (release-readiness harness image, M5;
//! defense in depth). The helper runs as LocalSystem and forwards the
//! daemon's compute-system document to HCS, so without this a document could
//! name any file on the machine as a writable disk. The worker opens
//! attachments as the per-VM account, not as SYSTEM (measured: a SYSTEM-only
//! file is refused), so this is the second wall, not the first: the helper
//! refuses a disk the connecting principal does not own.
//!
//! Pure: the owner lookup is injected, so the decision is unit-tested on
//! every lane; the Windows server passes `proxenos_hcs::file_owner_sid`.

use proxenos_hcs::DiskAttachment;

/// Admit `attachments` only if each is owned by `peer_sid`, except the
/// read-only boot disk at controller 0 LUN 0 (the daemon's read-only guest
/// rootdisk, whose owner depends on how the guest image was installed and
/// which grants no write). A missing peer SID refuses any checked disk.
pub fn check_disk_owners(
    attachments: &[DiskAttachment],
    peer_sid: Option<&str>,
    mut owner_of: impl FnMut(&str) -> Result<String, String>,
) -> Result<(), String> {
    for disk in attachments {
        if disk.controller == "0" && disk.lun == "0" && disk.read_only {
            continue;
        }
        let Some(peer) = peer_sid else {
            return Err(format!(
                "refusing SCSI {}:{} ({}): the client's SID is unknown",
                disk.controller, disk.lun, disk.path
            ));
        };
        let owner = owner_of(&disk.path).map_err(|e| {
            format!(
                "refusing SCSI {}:{} ({}): its owner cannot be read: {e}",
                disk.controller, disk.lun, disk.path
            )
        })?;
        if owner != peer {
            return Err(format!(
                "refusing SCSI {}:{} ({}): owned by {owner}, not the client {peer}",
                disk.controller, disk.lun, disk.path
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: &str = "S-1-5-21-1-2-3-1001";

    fn disk(lun: &str, path: &str, read_only: bool) -> DiskAttachment {
        DiskAttachment {
            controller: "0".into(),
            lun: lun.into(),
            path: path.into(),
            read_only,
        }
    }

    fn owners(path: &str) -> Result<String, String> {
        match path {
            r"C:\u\harness_image.vhdx" => Ok(PEER.into()),
            r"C:\Windows\System32\config\SAM" => Ok("S-1-5-18".into()),
            r"C:\g\rootdisk.vhdx" => Ok("S-1-5-32-544".into()),
            _ => Err("access denied".into()),
        }
    }

    #[test]
    fn the_peers_own_image_is_admitted_beside_the_read_only_rootdisk() {
        let atts = [
            disk("0", r"C:\g\rootdisk.vhdx", true),
            disk("1", r"C:\u\harness_image.vhdx", false),
        ];
        check_disk_owners(&atts, Some(PEER), owners).unwrap();
    }

    /// M5's case: a writable disk the peer does not own (here SYSTEM's) is
    /// refused, as is one whose owner the helper cannot read.
    #[test]
    fn a_disk_the_peer_does_not_own_is_refused() {
        let err = check_disk_owners(
            &[disk("1", r"C:\Windows\System32\config\SAM", false)],
            Some(PEER),
            owners,
        )
        .unwrap_err();
        assert!(err.contains("owned by S-1-5-18"), "{err}");
        assert!(
            check_disk_owners(&[disk("1", r"C:\x", false)], Some(PEER), owners)
                .unwrap_err()
                .contains("cannot be read")
        );
    }

    /// Only the read-only LUN-0 rootdisk skips the check: the same disk
    /// writable, or read-only on another LUN, is checked.
    #[test]
    fn only_the_read_only_boot_disk_is_exempt() {
        let root = r"C:\g\rootdisk.vhdx";
        for atts in [
            [disk("0", root, false)],
            [disk("1", root, true)],
            [DiskAttachment {
                controller: "1".into(),
                ..disk("0", root, true)
            }],
        ] {
            assert!(check_disk_owners(&atts, Some(PEER), owners).is_err());
        }
    }

    #[test]
    fn an_unknown_peer_admits_no_checked_disk() {
        assert!(
            check_disk_owners(
                &[disk("1", r"C:\u\harness_image.vhdx", false)],
                None,
                owners
            )
            .unwrap_err()
            .contains("SID is unknown")
        );
        check_disk_owners(&[disk("0", r"C:\g\rootdisk.vhdx", true)], None, owners).unwrap();
    }

    /// The server's two steps over one document: read the attachments back,
    /// then check their owners.
    fn check_document(json: &str) -> Result<(), String> {
        let attachments = proxenos_hcs::document_disk_attachments(json)?;
        check_disk_owners(&attachments, Some(PEER), owners)
    }

    /// The daemon's real shape: a rootdisk the peer does not own (exempt),
    /// the peer's harness image, a Plan9 share and its HvSocket services.
    fn builder_document(harness_image: &str) -> String {
        use proxenos_hcs::{
            ComputeSystemDocument, PLAN9_PORT, SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES,
            service_guid_for_port,
        };
        let principals = [SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES, PEER];
        ComputeSystemDocument::new("proxenos")
            .kernel(r"C:\g\bzImage", "console=ttyS0 root=/dev/sda ro")
            .resources(2048, 2)
            .com0_named_pipe(r"\\.\pipe\proxenos-com0-x")
            .service(&service_guid_for_port(52000), true, &principals)
            .scsi_rootdisk(r"C:\g\rootdisk.vhdx")
            .scsi_harness_image(harness_image)
            .plan9_share("proxenos_mount_0", r"C:\u\ws", false)
            .service(
                &service_guid_for_port(PLAN9_PORT),
                true,
                &[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES],
            )
            .to_json()
    }

    #[test]
    fn a_builder_document_is_admitted_end_to_end() {
        check_document(&builder_document(r"C:\u\harness_image.vhdx")).unwrap();
        let err = check_document(&builder_document(r"C:\Windows\System32\config\SAM")).unwrap_err();
        assert!(err.contains("owned by S-1-5-18"), "{err}");
    }

    /// The same document with SYSTEM's file smuggled past the SCSI reading —
    /// on a device proxd never emits, or as a first `Scsi` a last-wins parse
    /// would not see — is refused before any owner is read.
    #[test]
    fn a_disk_smuggled_past_the_scsi_reading_is_refused() {
        let doc = builder_document(r"C:\u\harness_image.vhdx");
        let sam = r#"{"0":{"Attachments":{"1":{"Path":"C:\\Windows\\System32\\config\\SAM"}}}}"#;
        let pmem = doc.replacen(
            r#""Devices":{"#,
            &format!(r#""Devices":{{"VirtualPMem":{sam},"#),
            1,
        );
        let twice = doc.replacen(
            r#""Devices":{"#,
            &format!(r#""Devices":{{"Scsi":{sam},"#),
            1,
        );
        for (bad, want) in [
            (pmem, r#"refusing device "VirtualPMem""#),
            (twice, r#"duplicate key "Scsi""#),
        ] {
            let err = proxenos_hcs::document_disk_attachments(&bad).unwrap_err();
            assert!(err.contains(want), "{err}");
        }
    }
}
