// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A typed SchemaVersion-2.1 compute-system-document builder. Pure: the HCS field
//! names live in one place (the `#[serde(rename_all = "PascalCase")]` structs) so
//! they can't drift, and `serde_json` auto-escapes the Windows backslash paths
//! (`C:\Users\Public\...`) — the reason a typed builder beats a `format!` template
//! here. Compiles on every platform; the smoke test / M12.3 build the document and
//! hand the JSON to `ComputeSystem::create`.

use std::collections::BTreeMap;

use proxenos_types::Guid;
use serde::{Deserialize, Serialize};

/// SDDL alias for `LocalSystem`.
pub const SID_LOCAL_SYSTEM: &str = "SY";
/// The per-VM worker virtual account `NT VIRTUAL MACHINE\Virtual Machines`
/// (well-known SID `S-1-5-83-0`) — needs to bind/connect the HvSocket service.
pub const SID_VIRTUAL_MACHINES: &str = "S-1-5-83-0";

/// Build a **scoped** SDDL DACL granting full access (`FA`) to each principal SID,
/// e.g. `["SY", "S-1-5-83-0"]` -> `D:P(A;;FA;;;SY)(A;;FA;;;S-1-5-83-0)`.
///
/// This is the access-control half of ADR-0007 D1 (which principals may bind the
/// host listener / connect the guest endpoint). It is **never** the spike harness's
/// World setting (`D:P(A;;FA;;;WD)`); the retained `SandboxControlHello` nonce is
/// the defense-in-depth behind it. M12.2 scopes the control service to
/// `[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES]`; M12.5 appends the proxd service
/// account's SID (the seam).
pub fn scoped_dacl(principals: &[&str]) -> String {
    let mut s = String::from("D:P");
    for sid in principals {
        s.push_str("(A;;FA;;;");
        s.push_str(sid);
        s.push(')');
    }
    s
}

/// The fixed HvSocket service port Windows' `vp9fs` serves Plan9 (9P2000.L) shares
/// on. All of a UVM's host `Bind` shares mux on this ONE port, distinguished by the
/// per-share `AccessName` (the guest's 9p `aname`) — unlike the Firecracker tier's
/// port-per-share. The daemon runs no listener here: `vp9fs` binds the port as the
/// vmwp worker account (`SID_VIRTUAL_MACHINES`) and serves each share with the rights
/// of the token it was added with. (byzantion/9.7, owed release-readiness/t6/03)
pub const PLAN9_PORT: u32 = 564;

/// hcsshim `Plan9FlagLinuxMetadata` — `vp9fs` serves Linux uid/gid/mode metadata
/// over the share (required for the Linux guest). The recorded S1 probe used `4`.
const PLAN9_FLAG_LINUX_METADATA: i32 = 0x4;

/// hcsshim `Plan9FlagReadOnly` — host-side write refusal: `vp9fs` rejects writes
/// regardless of the guest's own mount flags (the ledger-5 RO enforcement).
const PLAN9_FLAG_READ_ONLY: i32 = 0x1;

/// hcsshim `Plan9FlagCaseSensitive` — case-sensitive name handling on the share.
/// Always set (byzantion/9.8, the S3 ladder's rung 1): under `LinuxMetadata`
/// alone NTFS case-insensitivity shows through (`touch a A` yields ONE file and
/// the contents collide — the recorded A3 case-probe finding), which silently
/// corrupts Linux workloads that carry case-differing names.
const PLAN9_FLAG_CASE_SENSITIVE: i32 = 0x8;

/// hcsshim `Plan9FlagUseShareRootIdentity`: `vp9fs` serves the share with the
/// rights of the token that it was added with (owed release-readiness/t6/03).
/// Measured on Windows 11: the flag without a token changes nothing.
const PLAN9_FLAG_USE_SHARE_ROOT_IDENTITY: i32 = 0x10;

// ---- The serde model of the SchemaVersion-2.1 document. ----
// Field idents are snake_case; `rename_all = "PascalCase"` renders the HCS names.
// Only `SizeInMB` needs an explicit rename (an all-caps acronym PascalCase would
// otherwise mangle to `SizeInMb`).
//
// `deny_unknown_fields` on every struct is the helper's allow-list
// ([`check_document_keys`]): a struct without it lets its object carry any key.

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct SchemaVersion {
    major: u32,
    minor: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct LinuxKernelDirect {
    kernel_file_path: String,
    // Omitted from the wire when `None` (a VHDX/rootdisk boot is initrd-less off
    // `root=/dev/sda ro`; an initrd boot — e.g. the control-plane smoke test —
    // sets it). Mirrors the `Devices.plan9` skip-if-none idiom.
    #[serde(skip_serializing_if = "Option::is_none")]
    init_rd_path: Option<String>,
    kernel_cmd_line: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Chipset {
    linux_kernel_direct: LinuxKernelDirect,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Memory {
    #[serde(rename = "SizeInMB")]
    size_in_mb: u32,
    allow_overcommit: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Processor {
    count: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct ComputeTopology {
    memory: Memory,
    processor: Processor,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct ServiceConfig {
    allow_wildcard_binds: bool,
    bind_security_descriptor: String,
    connect_security_descriptor: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct HvSocketConfig {
    default_bind_security_descriptor: String,
    default_connect_security_descriptor: String,
    service_table: BTreeMap<String, ServiceConfig>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct HvSocket {
    hv_socket_config: HvSocketConfig,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct ComPort {
    named_pipe: String,
}

/// A single `vp9fs` Plan9 share in the compute-system document. All shares mux on
/// [`PLAN9_PORT`]; `access_name` is the guest's 9p `aname` (and the `proxenos.mount9p`
/// token's aname). The recorded S1 probe shape: `{Name, AccessName, Path, Port, Flags}`.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Plan9Share {
    name: String,
    access_name: String,
    path: String,
    port: u32,
    flags: i32,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Plan9 {
    shares: Vec<Plan9Share>,
}

/// The change that adds one share to a running compute system. Never read back, and
/// no part of the document.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct AddPlan9Share {
    resource_path: &'static str,
    request_type: &'static str,
    settings: Plan9Share,
}

/// The `HcsModifyComputeSystem` request that adds the share `aname` of `host_path`,
/// served with the rights of the token that goes with the call: `readonly` or not,
/// `UseShareRootIdentity` is always there (owed release-readiness/t6/03).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn add_plan9_share_request(aname: &str, host_path: &str, readonly: bool) -> String {
    let request = AddPlan9Share {
        resource_path: "VirtualMachine/Devices/Plan9/Shares",
        request_type: "Add",
        settings: Plan9Share {
            name: aname.to_owned(),
            access_name: aname.to_owned(),
            path: host_path.to_owned(),
            port: PLAN9_PORT,
            flags: PLAN9_FLAG_LINUX_METADATA
                | PLAN9_FLAG_CASE_SENSITIVE
                | PLAN9_FLAG_USE_SHARE_ROOT_IDENTITY
                | if readonly { PLAN9_FLAG_READ_ONLY } else { 0 },
        },
    };
    serde_json::to_string(&request).expect("plain data always serializes")
}

/// A single SCSI attachment. The byzantion/9.9 VHDX rootdisk is
/// `{ Type: "VirtualDisk", Path: "...rootdisk.vhdx", ReadOnly: true }` — HCS
/// attaches it read-only so the guest enumerates it as `/dev/sda` and boots
/// `root=/dev/sda ro`.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Attachment {
    // `Type` would PascalCase-mangle from a renamed ident (and `type` is a
    // keyword), so pin the wire name explicitly.
    #[serde(rename = "Type")]
    attachment_type: String,
    path: String,
    read_only: bool,
}

/// A SCSI controller with LUN-indexed attachments (the hcsshim shape:
/// `Devices.Scsi["0"].Attachments["0"] = Attachment`).
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Scsi {
    attachments: BTreeMap<String, Attachment>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Devices {
    hv_socket: HvSocket,
    com_ports: BTreeMap<String, ComPort>,
    // Absent from the wire (no `Plan9` key) when the sandbox declares no host `Bind`
    // shares — a skip-if-none (byzantion/9.7).
    #[serde(skip_serializing_if = "Option::is_none")]
    plan9: Option<Plan9>,
    // Absent (no `Scsi` key) when the guest boots an initrd; present with the
    // read-only VHDX rootdisk (byzantion/9.9) — the twin skip-if-none.
    #[serde(skip_serializing_if = "Option::is_none")]
    scsi: Option<BTreeMap<String, Scsi>>,
}

/// Every key [`Devices`] can put on the wire (its fields, PascalCased). The
/// helper refuses any other `Devices` key: a disk can ride a device its reader
/// never looks at (`VirtualPMem`, `VirtualSmb`, a `scsi` that a
/// case-insensitive consumer would honour), and proxd emits none of them. A
/// test pins this against a builder document with every device present.
const DEVICE_KEYS: [&str; 4] = ["HvSocket", "ComPorts", "Plan9", "Scsi"];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct VirtualMachine {
    stop_on_reset: bool,
    chipset: Chipset,
    compute_topology: ComputeTopology,
    devices: Devices,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Document {
    schema_version: SchemaVersion,
    owner: String,
    should_terminate_on_last_handle_closed: bool,
    virtual_machine: VirtualMachine,
}

/// Builder for a SchemaVersion-2.1 direct-kernel-boot compute-system document.
///
/// ```ignore
/// let svc = proxenos_hcs::service_guid_for_port(52000);
/// let json = ComputeSystemDocument::new("proxenos")
///     .kernel(r"C:\Users\Public\kernel", cmdline)
///     .initrd(r"C:\Users\Public\initrd.cpio.gz")
///     .resources(1024, 2)
///     .com0_named_pipe(r"\\.\pipe\proxenos-com0")
///     .service(&svc, true, &[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES])
///     .to_json();
/// ```
pub struct ComputeSystemDocument {
    owner: String,
    kernel_file_path: String,
    init_rd_path: String,
    kernel_cmd_line: String,
    memory_mib: u32,
    processor_count: u32,
    com0_named_pipe: String,
    services: BTreeMap<String, ServiceConfig>,
    plan9_device: bool,
    plan9_shares: Vec<Plan9Share>,
    scsi_rootdisk: Option<String>,
    scsi_harness_image: Option<String>,
}

impl ComputeSystemDocument {
    /// A new document for `owner` with default resources (1024 MiB, 2 vCPUs) and
    /// no kernel/services yet.
    pub fn new(owner: impl Into<String>) -> Self {
        Self {
            owner: owner.into(),
            kernel_file_path: String::new(),
            init_rd_path: String::new(),
            kernel_cmd_line: String::new(),
            memory_mib: 1024,
            processor_count: 2,
            com0_named_pipe: String::new(),
            services: BTreeMap::new(),
            plan9_device: false,
            plan9_shares: Vec::new(),
            scsi_rootdisk: None,
            scsi_harness_image: None,
        }
    }

    /// Set the direct-boot kernel and kernel command line. `InitRdPath` is omitted
    /// from the wire unless [`Self::initrd`] is also called (the byzantion/9.9
    /// initrd-less VHDX boot leaves it unset; the control-plane smoke test adds an
    /// initrd). The cmdline is caller-supplied (it carries
    /// `proxenos.sandbox_id`/`proxenos.nonce` in production).
    pub fn kernel(
        mut self,
        kernel_file_path: impl Into<String>,
        kernel_cmd_line: impl Into<String>,
    ) -> Self {
        self.kernel_file_path = kernel_file_path.into();
        self.kernel_cmd_line = kernel_cmd_line.into();
        self
    }

    /// Attach a single-file initramfs (`LinuxKernelDirect.InitRdPath`), loaded into
    /// guest RAM — the initrd boot arm (the control-only M12.2 HCS smoke test). The
    /// twin of [`Self::scsi_rootdisk`]; a document declares at most one. Omitted
    /// from the wire when never called (the VHDX rootdisk boot).
    pub fn initrd(mut self, init_rd_path: impl Into<String>) -> Self {
        self.init_rd_path = init_rd_path.into();
        self
    }

    /// Set the VM memory (MiB) and vCPU count.
    pub fn resources(mut self, memory_mib: u32, processor_count: u32) -> Self {
        self.memory_mib = memory_mib;
        self.processor_count = processor_count;
        self
    }

    /// Set the COM0 serial-console named pipe (for boot diagnostics).
    pub fn com0_named_pipe(mut self, pipe: impl Into<String>) -> Self {
        self.com0_named_pipe = pipe.into();
        self
    }

    /// Add an HvSocket service-table entry keyed by `service_guid`, with the
    /// bind/connect security descriptors **scoped** to `principals` (see
    /// [`scoped_dacl`]).
    pub fn service(
        mut self,
        service_guid: &Guid,
        allow_wildcard_binds: bool,
        principals: &[&str],
    ) -> Self {
        let dacl = scoped_dacl(principals);
        self.services.insert(
            service_guid.to_string(),
            ServiceConfig {
                allow_wildcard_binds,
                bind_security_descriptor: dacl.clone(),
                connect_security_descriptor: dacl,
            },
        );
        self
    }

    /// List a share in the document, as proxd did until owed release-readiness/t6/03:
    /// the helper refuses such a document, and the tests build one here.
    #[cfg(test)]
    pub(crate) fn plan9_share(
        mut self,
        aname: impl Into<String>,
        host_path: impl Into<String>,
        readonly: bool,
    ) -> Self {
        let aname = aname.into();
        let flags = PLAN9_FLAG_LINUX_METADATA
            | PLAN9_FLAG_CASE_SENSITIVE
            | if readonly { PLAN9_FLAG_READ_ONLY } else { 0 };
        self.plan9_shares.push(Plan9Share {
            name: aname.clone(),
            access_name: aname,
            path: host_path.into(),
            port: PLAN9_PORT,
            flags,
        });
        self
    }

    /// Give the compute system a `Plan9` device with no share in it, for shares that
    /// are added once it runs (owed release-readiness/t6/03). The caller also adds
    /// the [`PLAN9_PORT`] service entry.
    pub fn plan9_device(mut self) -> Self {
        self.plan9_device = true;
        self
    }

    /// Attach `vhdx_path` as the read-only SCSI rootdisk (controller 0, LUN 0 —
    /// the guest enumerates it as `/dev/sda`, booting `root=/dev/sda ro`). Always
    /// read-only (byzantion/9.9 ledger 8 — the read-only-root posture); pairs with
    /// an empty `init_rd_path` (the initrd-less LCOW boot). Materializes as
    /// `Devices.Scsi["0"].Attachments["0"] = {Type:"VirtualDisk", Path, ReadOnly:
    /// true}`; absent when never called (an initrd-only boot, e.g. the smoke test).
    pub fn scsi_rootdisk(mut self, vhdx_path: impl Into<String>) -> Self {
        self.scsi_rootdisk = Some(vhdx_path.into());
        self
    }

    /// Attach the recipe's harness image `vhdx_path` READ-WRITE at SCSI
    /// controller 0, LUN 1 (release-readiness harness image): behind the
    /// LUN-0 rootdisk, so the guest enumerates it as `/dev/sdb` — the node the
    /// `proxenos.disk` token names. Materializes as
    /// `Devices.Scsi["0"].Attachments["1"] = {Type:"VirtualDisk", Path,
    /// ReadOnly: false}`.
    pub fn scsi_harness_image(mut self, vhdx_path: impl Into<String>) -> Self {
        self.scsi_harness_image = Some(vhdx_path.into());
        self
    }

    /// Serialize to the HCS compute-system-document JSON.
    pub fn to_json(&self) -> String {
        let mut com_ports = BTreeMap::new();
        com_ports.insert(
            "0".to_string(),
            ComPort {
                named_pipe: self.com0_named_pipe.clone(),
            },
        );
        let doc = Document {
            schema_version: SchemaVersion { major: 2, minor: 1 },
            owner: self.owner.clone(),
            should_terminate_on_last_handle_closed: true,
            virtual_machine: VirtualMachine {
                stop_on_reset: true,
                chipset: Chipset {
                    linux_kernel_direct: LinuxKernelDirect {
                        kernel_file_path: self.kernel_file_path.clone(),
                        // Omit InitRdPath when empty (the VHDX arm passes "").
                        init_rd_path: (!self.init_rd_path.is_empty())
                            .then(|| self.init_rd_path.clone()),
                        kernel_cmd_line: self.kernel_cmd_line.clone(),
                    },
                },
                compute_topology: ComputeTopology {
                    memory: Memory {
                        size_in_mb: self.memory_mib,
                        allow_overcommit: true,
                    },
                    processor: Processor {
                        count: self.processor_count,
                    },
                },
                devices: Devices {
                    hv_socket: HvSocket {
                        hv_socket_config: HvSocketConfig {
                            // HvSocketConfig-level defaults: SYSTEM + Builtin Admins
                            // (scoped, not World) — the per-service entries below are
                            // the load-bearing ones.
                            default_bind_security_descriptor: "D:P(A;;FA;;;SY)(A;;FA;;;BA)"
                                .to_string(),
                            default_connect_security_descriptor: "D:P(A;;FA;;;SY)(A;;FA;;;BA)"
                                .to_string(),
                            service_table: self.services.clone(),
                        },
                    },
                    com_ports,
                    plan9: (self.plan9_device || !self.plan9_shares.is_empty()).then(|| Plan9 {
                        shares: self.plan9_shares.clone(),
                    }),
                    scsi: self.scsi_attachments().map(|attachments| {
                        let mut scsi = BTreeMap::new();
                        scsi.insert("0".to_string(), Scsi { attachments });
                        scsi
                    }),
                },
            },
        };
        // The document is plain data (no maps with non-string keys, no floats), so
        // serialization is infallible.
        serde_json::to_string(&doc).expect("compute-system document always serializes")
    }

    /// Controller 0's LUN map: the read-only rootdisk at LUN 0, the writable
    /// harness image at LUN 1; `None` (no `Scsi` device) when neither is set.
    fn scsi_attachments(&self) -> Option<BTreeMap<String, Attachment>> {
        let mut attachments = BTreeMap::new();
        for (lun, path, read_only) in [
            ("0", &self.scsi_rootdisk, true),
            ("1", &self.scsi_harness_image, false),
        ] {
            if let Some(path) = path {
                attachments.insert(
                    lun.to_string(),
                    Attachment {
                        attachment_type: "VirtualDisk".to_string(),
                        path: path.clone(),
                        read_only,
                    },
                );
            }
        }
        (!attachments.is_empty()).then_some(attachments)
    }
}

/// One SCSI disk attachment a compute-system document names, as the helper
/// reads it back (the M5 check: it never trusts the daemon's document shape).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskAttachment {
    /// The SCSI controller key (`"0"`).
    pub controller: String,
    /// The LUN key (`"0"`, `"1"`, …).
    pub lun: String,
    /// The host file the worker will open.
    pub path: String,
    /// Whether the attachment is read-only.
    pub read_only: bool,
}

/// Every `VirtualMachine.Devices.Scsi.<controller>.Attachments.<lun>` entry
/// of a compute-system document. The document must read the same here as in
/// HCS, so it is refused outright when it repeats a key anywhere (see
/// `NoDuplicateKeys`), names a `Devices` key outside `DEVICE_KEYS`, or
/// spells a key this reader follows in another case. A malformed `Scsi`
/// section (a non-object, an attachment without a string `Path`, a
/// non-boolean `ReadOnly`) is an `Err`, never a silently skipped disk; an
/// absent `ReadOnly` reads as writable (the stricter reading); a document
/// without `Scsi` has none.
pub fn document_disk_attachments(document_json: &str) -> Result<Vec<DiskAttachment>, String> {
    serde_json::from_str::<NoDuplicateKeys>(document_json)
        .map_err(|e| format!("document is not strict JSON: {e}"))?;
    let doc: serde_json::Value =
        serde_json::from_str(document_json).map_err(|e| format!("document is not JSON: {e}"))?;
    let devices = match field(&doc, "VirtualMachine", "the document")? {
        Some(vm) => field(vm, "Devices", "VirtualMachine")?,
        None => None,
    };
    let Some(devices) = devices else {
        return Ok(Vec::new());
    };
    let devices = devices
        .as_object()
        .ok_or("VirtualMachine.Devices is not an object")?;
    if let Some(key) = devices.keys().find(|k| !DEVICE_KEYS.contains(&k.as_str())) {
        return Err(format!(
            "refusing device {key:?}: proxd emits only {}",
            DEVICE_KEYS.join(", ")
        ));
    }
    let Some(scsi) = devices.get("Scsi") else {
        return Ok(Vec::new());
    };
    let controllers = scsi.as_object().ok_or("Devices.Scsi is not an object")?;
    let mut out = Vec::new();
    for (controller, body) in controllers {
        let at = format!("Scsi.{controller}");
        let Some(attachments) = field(body, "Attachments", &at)? else {
            continue;
        };
        let attachments = attachments
            .as_object()
            .ok_or_else(|| format!("{at}.Attachments is not an object"))?;
        for (lun, attachment) in attachments {
            let at = format!("{at}.Attachments.{lun}");
            let path = field(attachment, "Path", &at)?
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| format!("{at} has no string Path"))?;
            let read_only = match field(attachment, "ReadOnly", &at)? {
                None => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| format!("{at}.ReadOnly is not a boolean"))?,
            };
            out.push(DiskAttachment {
                controller: controller.clone(),
                lun: lun.clone(),
                path: path.to_string(),
                read_only,
            });
        }
    }
    Ok(out)
}

/// Refuse a document that holds a field [`ComputeSystemDocument`] cannot write,
/// by reading it into the builder's own types: an unknown field in any object, a
/// missing one, or a value of another type is an `Err`. Three shapes the builder
/// never writes still pass: an object written as a JSON array of its values in
/// field order, a `null` optional field, and an extra entry in a map keyed by an
/// id (`ServiceTable`, `ComPorts`, `Scsi`, `Attachments`), such as a second COM
/// port. None can carry an unknown field: an entry's value is still read into its
/// own type.
/// The LocalSystem helper calls this before HCS, because a key proxd never
/// writes (`GuestState`, `Chipset.Uefi`, `HostingSystemId`) may name a host
/// file HCS would open on the helper's authority (owed release-readiness/t6/02).
///
/// It checks keys and types, not values. It keeps the last of two equal keys
/// in a map, so the caller also runs [`document_disk_attachments`], which
/// refuses a repeated key anywhere.
pub fn check_document_keys(document_json: &str) -> Result<(), String> {
    serde_json::from_str::<Document>(document_json)
        .map(drop)
        .map_err(|e| format!("refusing a document proxd does not write: {e}"))
}

/// Refuse a document that names a RAM disk (`LinuxKernelDirect.InitRdPath`): the
/// guest boots from its rootdisk, so proxd never sends one. [`check_document_keys`]
/// admits the field, because [`ComputeSystemDocument::initrd`] writes it for the
/// smoke test, which does not go through the helper.
pub fn check_no_ram_disk(document_json: &str) -> Result<(), String> {
    let document: Document =
        serde_json::from_str(document_json).map_err(|e| format!("document is not proxd's: {e}"))?;
    match document
        .virtual_machine
        .chipset
        .linux_kernel_direct
        .init_rd_path
    {
        None => Ok(()),
        Some(_) => Err(
            "refusing a document that names a RAM disk (InitRdPath): proxd never sends one"
                .to_string(),
        ),
    }
}

/// Refuse a document that lists a Plan9 share. Windows serves such a share without
/// the user's token, and so past the access lists inside the folder (owed
/// release-readiness/t6/03, measured). The empty device that
/// [`ComputeSystemDocument::plan9_device`] writes passes.
pub fn check_no_plan9_share(document_json: &str) -> Result<(), String> {
    let document: Document =
        serde_json::from_str(document_json).map_err(|e| format!("document is not proxd's: {e}"))?;
    match document.virtual_machine.devices.plan9 {
        Some(plan9) if !plan9.shares.is_empty() => Err(
            "refusing a document that lists a shared folder: the shares come with the start \
             request (proxd is older than this helper?)"
                .to_string(),
        ),
        _ => Ok(()),
    }
}

/// The host files that the VM boots from: its kernel, and the read-only disk at
/// controller 0, LUN 0. The owner check of the disks leaves both out.
pub fn document_boot_files(document_json: &str) -> Result<Vec<String>, String> {
    let document: Document =
        serde_json::from_str(document_json).map_err(|e| format!("document is not proxd's: {e}"))?;
    let kernel = document
        .virtual_machine
        .chipset
        .linux_kernel_direct
        .kernel_file_path;
    let disk = document_disk_attachments(document_json)?
        .into_iter()
        .find(|disk| disk.controller == "0" && disk.lun == "0" && disk.read_only);
    Ok(std::iter::once(kernel)
        .chain(disk.map(|disk| disk.path))
        .collect())
}

/// `value[name]`, refusing a key that matches `name` only ignoring ASCII case:
/// a case-insensitive consumer would read that key where this reader would
/// not. Unambiguous because [`NoDuplicateKeys`] has already refused two keys
/// that fold to one.
fn field<'a>(
    value: &'a serde_json::Value,
    name: &str,
    at: &str,
) -> Result<Option<&'a serde_json::Value>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{at} is not an object"))?;
    match object.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
        None => Ok(None),
        Some((k, v)) if k == name => Ok(Some(v)),
        Some((k, _)) => Err(format!("{at} spells {name:?} as {k:?}")),
    }
}

/// The strict-JSON pass: walks any JSON value, keeps nothing, and errors on
/// an object that repeats a key (compared ignoring ASCII case).
/// `serde_json::Value` keeps the LAST of two equal keys where another parser
/// may keep the first, so a repeated `Scsi` lets the checked view and the
/// effective one differ; the case fold covers a consumer that matches keys
/// case-insensitively. Depth stays bounded by serde_json's recursion limit.
struct NoDuplicateKeys;

impl<'de> serde::Deserialize<'de> for NoDuplicateKeys {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NoDuplicateKeys)
    }
}

impl<'de> serde::de::Visitor<'de> for NoDuplicateKeys {
    type Value = NoDuplicateKeys;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON value without a repeated object key")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<NoDuplicateKeys>()?.is_some() {}
        Ok(self)
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        let mut seen = std::collections::BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            // proxd's builder emits ASCII keys only; a non-ASCII one could
            // fold onto a followed key under a Unicode case mapping (`ſ`
            // uppercases to `S`) that the ASCII fold below cannot see.
            if !key.is_ascii() {
                return Err(serde::de::Error::custom(format_args!(
                    "non-ASCII key {key:?}"
                )));
            }
            if !seen.insert(key.to_ascii_lowercase()) {
                return Err(serde::de::Error::custom(format_args!(
                    "duplicate key {key:?}"
                )));
            }
            map.next_value::<NoDuplicateKeys>()?;
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn sample_json() -> String {
        let svc = crate::service_guid_for_port(52000);
        ComputeSystemDocument::new("proxenos")
            .kernel(r"C:\Users\Public\kernel", "console=ttyS0 rdinit=/init")
            .initrd(r"C:\Users\Public\initrd.cpio.gz")
            .resources(1024, 2)
            .com0_named_pipe(r"\\.\pipe\proxenos-com0")
            .service(&svc, true, &[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES])
            .to_json()
    }

    #[test]
    fn document_has_exact_hcs_field_names() {
        let json = sample_json();
        let v: Value = serde_json::from_str(&json).unwrap();

        assert_eq!(v["SchemaVersion"]["Major"], 2);
        assert_eq!(v["SchemaVersion"]["Minor"], 1);
        assert_eq!(v["ShouldTerminateOnLastHandleClosed"], true);

        let vm = &v["VirtualMachine"];
        assert_eq!(vm["StopOnReset"], true);
        let lkd = &vm["Chipset"]["LinuxKernelDirect"];
        // Path round-trips unescaped through the Value (serde escaped it on the wire).
        assert_eq!(lkd["KernelFilePath"], r"C:\Users\Public\kernel");
        assert_eq!(lkd["InitRdPath"], r"C:\Users\Public\initrd.cpio.gz");
        assert_eq!(lkd["KernelCmdLine"], "console=ttyS0 rdinit=/init");

        let topo = &vm["ComputeTopology"];
        assert_eq!(topo["Memory"]["SizeInMB"], 1024);
        assert_eq!(topo["Memory"]["AllowOvercommit"], true);
        assert_eq!(topo["Processor"]["Count"], 2);

        let cfg = &vm["Devices"]["HvSocket"]["HvSocketConfig"];
        let entry = &cfg["ServiceTable"]["0000cb20-facb-11e6-bd58-64006a7986d3"];
        assert_eq!(entry["AllowWildcardBinds"], true);
        assert_eq!(
            vm["Devices"]["ComPorts"]["0"]["NamedPipe"],
            r"\\.\pipe\proxenos-com0"
        );
    }

    #[test]
    fn service_descriptors_are_scoped_never_world() {
        let json = sample_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        let entry = &v["VirtualMachine"]["Devices"]["HvSocket"]["HvSocketConfig"]["ServiceTable"]["0000cb20-facb-11e6-bd58-64006a7986d3"];
        let scoped = "D:P(A;;FA;;;SY)(A;;FA;;;S-1-5-83-0)";
        assert_eq!(entry["BindSecurityDescriptor"], scoped);
        assert_eq!(entry["ConnectSecurityDescriptor"], scoped);
        // The spike's World descriptor must never appear.
        assert!(
            !json.contains("D:P(A;;FA;;;WD)"),
            "service descriptor must not be World"
        );
    }

    #[test]
    fn windows_paths_are_json_escaped_on_the_wire() {
        let json = sample_json();
        // serde_json escapes the backslashes; the wire form carries `\\`.
        assert!(json.contains(r"C:\\Users\\Public\\kernel"));
        // The acronym field name must be SizeInMB, never the PascalCase SizeInMb.
        assert!(json.contains("\"SizeInMB\":"));
        assert!(!json.contains("SizeInMb"));
    }

    #[test]
    fn scoped_dacl_builds_full_access_aces() {
        assert_eq!(scoped_dacl(&["SY"]), "D:P(A;;FA;;;SY)");
        assert_eq!(
            scoped_dacl(&[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES]),
            "D:P(A;;FA;;;SY)(A;;FA;;;S-1-5-83-0)"
        );
    }

    #[test]
    fn plan9_shares_carry_exact_flags_and_field_names() {
        let json = ComputeSystemDocument::new("proxenos")
            .kernel(r"C:\k", "console=ttyS0")
            .initrd(r"C:\i")
            .plan9_share("proxenos_mount_0", r"C:\host\ws", false)
            .plan9_share("proxenos_mount_1", r"C:\host\ro", true)
            .to_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        let shares = v["VirtualMachine"]["Devices"]["Plan9"]["Shares"]
            .as_array()
            .expect("Plan9.Shares is an array");
        assert_eq!(shares.len(), 2);

        // Flags math (byzantion/9.8 — CaseSensitive always set, the S3 rung 1):
        // rw = LinuxMetadata|CaseSensitive (12); ro = +ReadOnly (13).
        assert_eq!(shares[0]["Flags"], 12);
        assert_eq!(shares[1]["Flags"], 13);

        // The recorded S1-probe field names, the single port-564 mux, and
        // aname == AccessName == Name.
        assert_eq!(shares[0]["Name"], "proxenos_mount_0");
        assert_eq!(shares[0]["AccessName"], "proxenos_mount_0");
        assert_eq!(shares[0]["Path"], r"C:\host\ws");
        assert_eq!(shares[0]["Port"], 564);
        assert_eq!(shares[1]["AccessName"], "proxenos_mount_1");
        assert_eq!(shares[1]["Path"], r"C:\host\ro");
        assert_eq!(shares[1]["Port"], 564);
    }

    #[test]
    fn plan9_service_entry_is_scoped_never_world() {
        // The recorded S2 set: LocalSystem + the vmwp virtual account, never World,
        // no daemon SID (the daemon binds no listener on 564 — vp9fs serves).
        let svc = crate::service_guid_for_port(PLAN9_PORT);
        let json = ComputeSystemDocument::new("proxenos")
            .plan9_share("proxenos_mount_0", r"C:\host\ws", false)
            .service(&svc, true, &[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES])
            .to_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        // 564 == 0x234 -> Data1 big-endian.
        let entry = &v["VirtualMachine"]["Devices"]["HvSocket"]["HvSocketConfig"]["ServiceTable"]["00000234-facb-11e6-bd58-64006a7986d3"];
        let scoped = "D:P(A;;FA;;;SY)(A;;FA;;;S-1-5-83-0)";
        assert_eq!(entry["BindSecurityDescriptor"], scoped);
        assert_eq!(entry["ConnectSecurityDescriptor"], scoped);
        assert!(
            !json.contains("D:P(A;;FA;;;WD)"),
            "the 564 vp9fs service descriptor must never be World"
        );
    }

    #[test]
    fn no_plan9_shares_omits_the_device() {
        // A sandbox declaring no host Bind shares emits no `Plan9` device (the
        // crate's skip-if-none): no `Plan9` key on the wire at all.
        let json = sample_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert!(v["VirtualMachine"]["Devices"].get("Plan9").is_none());
        assert!(!json.contains("\"Plan9\""));
    }

    #[test]
    fn scsi_rootdisk_carries_exact_attachment_shape() {
        // The byzantion/9.9 VHDX arm: no initrd (InitRdPath omitted — `.initrd()`
        // never called) plus a read-only SCSI VirtualDisk at controller 0 / LUN 0
        // (-> guest /dev/sda).
        let json = ComputeSystemDocument::new("proxenos")
            .kernel(
                r"C:\Users\Public\bzImage",
                "console=ttyS0 root=/dev/sda ro rootwait init=/sbin/proxenos-init",
            )
            .scsi_rootdisk(r"C:\Users\Public\rootdisk.vhdx")
            .to_json();
        let v: Value = serde_json::from_str(&json).unwrap();

        // InitRdPath is omitted entirely (the initrd-less LCOW boot).
        let lkd = &v["VirtualMachine"]["Chipset"]["LinuxKernelDirect"];
        assert!(lkd.get("InitRdPath").is_none());
        assert!(!json.contains("InitRdPath"));

        let att = &v["VirtualMachine"]["Devices"]["Scsi"]["0"]["Attachments"]["0"];
        assert_eq!(att["Type"], "VirtualDisk");
        assert_eq!(att["Path"], r"C:\Users\Public\rootdisk.vhdx");
        assert_eq!(att["ReadOnly"], true);
        // The Windows path is backslash-escaped on the wire.
        assert!(json.contains(r"C:\\Users\\Public\\rootdisk.vhdx"));
    }

    /// Release-readiness harness image: the image rides controller 0 LUN 1,
    /// read-write, beside the read-only LUN-0 rootdisk (so the guest sees
    /// `/dev/sdb`), and the helper's reader returns both, exactly.
    #[test]
    fn harness_image_attaches_read_write_at_lun_1() {
        let json = ComputeSystemDocument::new("proxenos")
            .kernel(r"C:\k", "console=ttyS0")
            .scsi_rootdisk(r"C:\g\rootdisk.vhdx")
            .scsi_harness_image(r"C:\r\id\harness_image.vhdx")
            .to_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        let atts = &v["VirtualMachine"]["Devices"]["Scsi"]["0"]["Attachments"];
        assert_eq!(atts["0"]["Path"], r"C:\g\rootdisk.vhdx");
        assert_eq!(atts["0"]["ReadOnly"], true);
        assert_eq!(atts["1"]["Type"], "VirtualDisk");
        assert_eq!(atts["1"]["Path"], r"C:\r\id\harness_image.vhdx");
        assert_eq!(atts["1"]["ReadOnly"], false);
        assert_eq!(atts.as_object().unwrap().len(), 2);
        assert_eq!(
            document_disk_attachments(&json).unwrap(),
            vec![
                DiskAttachment {
                    controller: "0".into(),
                    lun: "0".into(),
                    path: r"C:\g\rootdisk.vhdx".into(),
                    read_only: true,
                },
                DiskAttachment {
                    controller: "0".into(),
                    lun: "1".into(),
                    path: r"C:\r\id\harness_image.vhdx".into(),
                    read_only: false,
                },
            ]
        );
        // Without the image, LUN 0 alone — the existing rootdisk shape.
        let json = ComputeSystemDocument::new("proxenos")
            .scsi_rootdisk(r"C:\g\rootdisk.vhdx")
            .to_json();
        assert_eq!(document_disk_attachments(&json).unwrap().len(), 1);
    }

    #[test]
    fn the_attachment_reader_fails_closed_on_a_malformed_scsi_section() {
        assert_eq!(document_disk_attachments("{}").unwrap(), vec![]);
        for bad in [
            "not json",
            r#"{"VirtualMachine":{"Devices":{"Scsi":[]}}}"#,
            r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":[]}}}}}"#,
            r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":{"1":{"Type":"VirtualDisk"}}}}}}}"#,
            r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":{"1":{"Path":"C:\\x","ReadOnly":"no"}}}}}}}"#,
        ] {
            assert!(document_disk_attachments(bad).is_err(), "{bad}");
        }
        // An absent ReadOnly is writable (the stricter reading).
        let atts = document_disk_attachments(
            r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":{"1":{"Path":"C:\\x"}}}}}}}"#,
        )
        .unwrap();
        assert!(!atts[0].read_only);
    }

    /// A builder document with every optional device present.
    fn every_device_json() -> String {
        ComputeSystemDocument::new("proxenos")
            .kernel(r"C:\k", "console=ttyS0")
            .com0_named_pipe(r"\\.\pipe\proxenos-com0")
            .service(
                &crate::service_guid_for_port(52000),
                true,
                &[SID_LOCAL_SYSTEM],
            )
            .plan9_share("proxenos_mount_0", r"C:\host\ws", false)
            .scsi_rootdisk(r"C:\g\rootdisk.vhdx")
            .scsi_harness_image(r"C:\r\id\harness_image.vhdx")
            .to_json()
    }

    /// `json` with `Devices[key] = body` added (or replaced).
    fn with_device(json: &str, key: &str, body: &str) -> String {
        let mut v: Value = serde_json::from_str(json).unwrap();
        v["VirtualMachine"]["Devices"][key] = serde_json::from_str(body).unwrap();
        v.to_string()
    }

    const SMUGGLED: &str =
        r#"{"0":{"Attachments":{"0":{"Path":"C:\\Windows\\System32\\config\\SAM"}}}}"#;

    /// The allow-list is exactly the builder's device set, so the check never
    /// refuses a document proxd builds, and a builder device added without an
    /// allow-list entry fails here before it fails on a Windows seat.
    #[test]
    fn the_device_allow_list_is_exactly_what_the_builder_emits() {
        let json = every_device_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        let mut keys: Vec<&str> = v["VirtualMachine"]["Devices"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        let mut allowed = DEVICE_KEYS.to_vec();
        allowed.sort_unstable();
        assert_eq!(keys, allowed);
        assert_eq!(document_disk_attachments(&json).unwrap().len(), 2);
    }

    /// A disk on a device the reader does not follow is refused, the device
    /// named; a case variant of an allowed key is such a device (alone it
    /// fails the allow-list, beside its canonical twin the duplicate pass).
    #[test]
    fn a_device_outside_the_allow_list_is_refused() {
        let initrd_only = sample_json();
        for key in ["VirtualPMem", "VirtualSmb", "scsi", "SCSI", "plan9"] {
            let err =
                document_disk_attachments(&with_device(&initrd_only, key, SMUGGLED)).unwrap_err();
            assert!(err.contains(&format!("refusing device {key:?}")), "{err}");
        }
        let err = document_disk_attachments(&with_device(&every_device_json(), "scsi", SMUGGLED))
            .unwrap_err();
        assert!(err.contains(r#"duplicate key "scsi""#), "{err}");
    }

    /// A builder document with every optional field present, the initrd too
    /// (no real boot sets both it and a rootdisk).
    fn every_field_json() -> String {
        ComputeSystemDocument::new("proxenos")
            .kernel(r"C:\k", "console=ttyS0")
            .initrd(r"C:\i")
            .com0_named_pipe(r"\\.\pipe\proxenos-com0")
            .service(
                &crate::service_guid_for_port(52000),
                true,
                &[SID_LOCAL_SYSTEM],
            )
            .plan9_share("proxenos_mount_0", r"C:\host\ws", false)
            .scsi_rootdisk(r"C:\g\rootdisk.vhdx")
            .scsi_harness_image(r"C:\r\id\harness_image.vhdx")
            .to_json()
    }

    /// The JSON pointer of every object in `value`, itself included.
    fn object_pointers(value: &Value, at: &str, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                out.push(at.to_string());
                for (key, child) in map {
                    object_pointers(child, &format!("{at}/{key}"), out);
                }
            }
            Value::Array(items) => {
                for (i, child) in items.iter().enumerate() {
                    object_pointers(child, &format!("{at}/{i}"), out);
                }
            }
            _ => {}
        }
    }

    /// Owed release-readiness/t6/02: every object of the document is closed.
    /// The four maps keyed by an id (a service GUID, a port, a controller, a
    /// LUN) admit a new key, so there the new entry's own shape refuses it.
    #[test]
    fn an_unknown_key_in_any_object_is_refused() {
        let doc: Value = serde_json::from_str(&every_field_json()).unwrap();
        let mut pointers = Vec::new();
        object_pointers(&doc, "", &mut pointers);
        assert_eq!(pointers.len(), 22, "{pointers:?}");
        let mut keyed_by_id = Vec::new();
        for pointer in &pointers {
            let mut bad = doc.clone();
            bad.pointer_mut(pointer).unwrap()["Unrecognized"] = serde_json::json!({});
            let err = check_document_keys(&bad.to_string())
                .expect_err(&format!("an unknown key at {pointer:?} is refused"));
            if !err.contains("unknown field `Unrecognized`") {
                assert!(err.contains("missing field"), "{pointer}: {err}");
                keyed_by_id.push(pointer.rsplit('/').next().unwrap());
            }
        }
        keyed_by_id.sort_unstable();
        assert_eq!(
            keyed_by_id,
            ["Attachments", "ComPorts", "Scsi", "ServiceTable"]
        );

        // The item's own examples, by name.
        for (pointer, key) in [
            ("", "HostingSystemId"),
            ("/VirtualMachine", "GuestState"),
            ("/VirtualMachine/Chipset", "Uefi"),
        ] {
            let mut bad = doc.clone();
            bad.pointer_mut(pointer).unwrap()[key] = serde_json::json!({});
            let err = check_document_keys(&bad.to_string()).unwrap_err();
            assert!(err.contains(&format!("unknown field `{key}`")), "{err}");
        }
    }

    /// The other way: no document the builder writes is refused, with every
    /// optional field, with an initrd alone, or with disks and no initrd.
    #[test]
    fn every_builder_document_passes_the_key_check() {
        for json in [every_field_json(), sample_json(), every_device_json()] {
            check_document_keys(&json).unwrap();
        }
    }

    /// A RAM disk is refused in either form the document's types can be written,
    /// and whatever its path is; a document without one passes.
    #[test]
    fn a_document_with_a_ram_disk_is_refused() {
        let direct = "/VirtualMachine/Chipset/LinuxKernelDirect";
        let mut as_array: Value = serde_json::from_str(&every_field_json()).unwrap();
        *as_array.pointer_mut(direct).unwrap() =
            serde_json::json!([r"C:\k", r"C:\i", "console=ttyS0"]);
        let mut empty_path: Value = serde_json::from_str(&every_device_json()).unwrap();
        empty_path.pointer_mut(direct).unwrap()["InitRdPath"] = serde_json::json!("");
        for json in [
            every_field_json(),
            as_array.to_string(),
            empty_path.to_string(),
        ] {
            check_document_keys(&json).expect("INSTRUMENT: the key check admits it");
            let err = check_no_ram_disk(&json).unwrap_err();
            assert!(err.contains("RAM disk (InitRdPath)"), "{err}");
        }
        check_no_ram_disk(&every_device_json()).unwrap();
    }

    /// Owed release-readiness/t6/03: the request to the letter. 28 and 29 are what
    /// makes Windows use the token that goes with it.
    #[test]
    fn a_share_is_added_with_the_flag_for_the_users_rights() {
        for (readonly, flags) in [(false, 28), (true, 29)] {
            assert_eq!(
                add_plan9_share_request("proxenos_mount_0", r"D:\a b\ws", readonly),
                format!(
                    r#"{{"ResourcePath":"VirtualMachine/Devices/Plan9/Shares","RequestType":"Add","Settings":{{"Name":"proxenos_mount_0","AccessName":"proxenos_mount_0","Path":"D:\\a b\\ws","Port":564,"Flags":{flags}}}}}"#
                )
            );
        }
    }

    /// Owed release-readiness/t6/03: a listed share is refused in either form the
    /// document's types can be written, the read-only one too. A document with the
    /// empty device passes every check of the helper, and so does one without.
    #[test]
    fn a_document_that_lists_a_share_is_refused() {
        let read_only = ComputeSystemDocument::new("proxenos")
            .plan9_share("proxenos_mount_0", r"C:\host\ws", true)
            .to_json();
        let as_array = with_device(
            &every_device_json(),
            "Plan9",
            r#"[[["proxenos_mount_0","proxenos_mount_0","C:\\host\\ws",564,12]]]"#,
        );
        for json in [every_device_json(), read_only, as_array] {
            check_document_keys(&json).expect("INSTRUMENT: the key check admits it");
            let err = check_no_plan9_share(&json).unwrap_err();
            assert!(err.contains("lists a shared folder"), "{err}");
        }

        let empty = ComputeSystemDocument::new("proxenos")
            .plan9_device()
            .to_json();
        let v: Value = serde_json::from_str(&empty).unwrap();
        assert_eq!(
            v["VirtualMachine"]["Devices"]["Plan9"],
            serde_json::json!({"Shares": []})
        );
        for json in [empty, sample_json()] {
            document_disk_attachments(&json).unwrap();
            check_document_keys(&json).unwrap();
            check_no_plan9_share(&json).unwrap();
        }
    }

    #[test]
    fn the_boot_files_are_the_kernel_and_the_read_only_boot_disk() {
        assert_eq!(
            document_boot_files(&every_device_json()).unwrap(),
            [r"C:\k", r"C:\g\rootdisk.vhdx"]
        );
        let image_only = ComputeSystemDocument::new("proxenos")
            .kernel(r"C:\k", "")
            .scsi_harness_image(r"C:\r\id\harness_image.vhdx")
            .to_json();
        assert_eq!(document_boot_files(&image_only).unwrap(), [r"C:\k"]);
    }

    /// serde_json keeps the last of two equal keys, so without the strict
    /// pass the first `Scsi` (the SAM disk) would go unread; repeats deeper
    /// down, in an array, or differing only in case are refused alike.
    #[test]
    fn a_repeated_key_anywhere_is_refused() {
        let benign = r#"{"0":{"Attachments":{"1":{"Path":"C:\\u\\image.vhdx"}}}}"#;
        let twice =
            format!(r#"{{"VirtualMachine":{{"Devices":{{"Scsi":{SMUGGLED},"Scsi":{benign}}}}}}}"#);
        let last_wins: Value = serde_json::from_str(&twice).unwrap();
        assert_eq!(
            last_wins.pointer("/VirtualMachine/Devices/Scsi/0/Attachments/1/Path"),
            Some(&Value::from(r"C:\u\image.vhdx"))
        );
        let err = document_disk_attachments(&twice).unwrap_err();
        assert!(err.contains(r#"duplicate key "Scsi""#), "{err}");
        for (bad, key) in [
            (
                r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":{"1":{"Path":"C:\\a","Path":"C:\\b"}}}}}}}"#,
                "Path",
            ),
            (
                r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":{"0":{"Path":"C:\\a","ReadOnly":true,"readonly":false}}}}}}}"#,
                "readonly",
            ),
            (
                r#"{"VirtualMachine":{"Devices":{"Plan9":{"Shares":[{"Path":"C:\\a","Path":"C:\\b"}]}}}}"#,
                "Path",
            ),
            (r#"{"Owner":"a","Owner":"b"}"#, "Owner"),
        ] {
            let err = document_disk_attachments(bad).unwrap_err();
            assert!(
                err.contains(&format!("duplicate key {key:?}")),
                "{bad}: {err}"
            );
        }
    }

    /// A non-ASCII key is refused anywhere: `Attachmentſ` (U+017F
    /// uppercases to `S`) escapes the ASCII fold, and a Unicode
    /// case-insensitive consumer would read it as `Attachments`.
    #[test]
    fn a_non_ascii_key_is_refused() {
        let bad = r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachmentſ":{"1":{"Path":"C:\\Windows\\System32\\config\\SAM"}}}}}}}"#;
        let err = document_disk_attachments(bad).unwrap_err();
        assert!(err.contains("non-ASCII key"), "{err}");
        // A non-ASCII VALUE (a path) is unaffected.
        let path = r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":{"1":{"Path":"C:\\Users\\zoë\\image.vhdx"}}}}}}}"#;
        assert_eq!(document_disk_attachments(path).unwrap().len(), 1);
    }

    /// A key the reader follows, spelled in another case, would hide its
    /// subtree from this reader but not from a case-insensitive HCS.
    #[test]
    fn a_key_on_the_read_path_in_another_case_is_refused() {
        for (bad, spelled) in [
            (
                r#"{"virtualMachine":{"Devices":{"VirtualPMem":{}}}}"#,
                "virtualMachine",
            ),
            (
                r#"{"VirtualMachine":{"devices":{"VirtualPMem":{}}}}"#,
                "devices",
            ),
            (
                r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"attachments":{"1":{"Path":"C:\\x"}}}}}}}"#,
                "attachments",
            ),
            (
                r#"{"VirtualMachine":{"Devices":{"Scsi":{"0":{"Attachments":{"0":{"Path":"C:\\x","readOnly":true}}}}}}}"#,
                "readOnly",
            ),
        ] {
            let err = document_disk_attachments(bad).unwrap_err();
            assert!(err.contains(&format!("as {spelled:?}")), "{bad}: {err}");
        }
    }

    #[test]
    fn no_rootdisk_omits_the_scsi_device() {
        // An initrd boot (e.g. the control-plane smoke test) declares no rootdisk:
        // no `Scsi` device on the wire, and InitRdPath present (the skip-if-none
        // twin of the Plan9 rule).
        let json = sample_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert!(v["VirtualMachine"]["Devices"].get("Scsi").is_none());
        assert!(!json.contains("\"Scsi\""));
        // sample_json() sets a non-empty initrd, so InitRdPath is present.
        assert_eq!(
            v["VirtualMachine"]["Chipset"]["LinuxKernelDirect"]["InitRdPath"],
            r"C:\Users\Public\initrd.cpio.gz"
        );
    }
}
