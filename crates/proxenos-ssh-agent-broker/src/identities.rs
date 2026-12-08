// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P3-5 — the identities filter: what a sandbox is shown of the operator's
//! keys (PRD decision 2's listing rule).
//!
//! `REQUEST_IDENTITIES` is forwarded upstream and the `IDENTITIES_ANSWER`
//! that comes back — `uint32 nkeys, (string blob, string comment) × nkeys`
//! — is rewritten before any byte of it reaches the sandbox: a key is
//! listed iff an `ssh-signing` grant covers its fingerprint, in the
//! upstream's order, and EVERY listed comment is replaced by the key's
//! fingerprint. The comment is operator metadata (`ssh-add` records the key
//! file's path or the operator's label) and the sandbox has no business
//! reading it; the fingerprint is what `ssh-add -l` shows anyway and what a
//! grant names, so the sandbox sees exactly the identity the grant does.
//!
//! The parse is stricter than OpenSSH's own client in two named ways.
//! `nkeys` is refused above [`MAX_AGENT_IDENTITIES`] BEFORE any entry is
//! read — the same cap `authfd.c` applies — so the count word alone decides
//! and no allocation follows it. Bytes after the last pair are refused where
//! `ssh_fetch_identitylist` would read `nkeys` pairs and ignore the rest
//! (`docs/future/0105`); nothing legitimate produces them.
//!
//! Certificates (`*-cert-v01@openssh.com` blobs) are withheld and counted,
//! never a reason to refuse the answer: OpenSSH fingerprints a certificate
//! as the key it certifies, so the raw-blob hash matches no grant and
//! listing one would show a key no grant covers; refusing the whole answer
//! would deny a sandbox its plain keys because the operator also holds a
//! certificate (`docs/future/0110`).
//!
//! Under `audit` posture ([`Coverage::advisory`]) every plain key is listed
//! — the posture records, it never refuses — and the keys that WOULD have
//! been withheld are counted, so the audit row carries what arming would
//! change. An empty answer is a state, not an error: it is also exactly what
//! a locked upstream agent returns; the daemon's health line, not these
//! counts, tells the two apart.
//!
//! gortyn/6.2 (P6-7): a key a human-in-loop record covers is listed too, and
//! at an enforcing posture its comment is the fingerprint followed by an
//! [`ApprovalPointer`] — the only non-fingerprint text an answer carries,
//! fixed, and true for the sandbox it is shown to. The hook is
//! [`Coverage::approval`], which only the seat's own local door fills
//! (gortyn/6.4c), at every posture; the forwarding door and the
//! `proxenos/ssh-agent/1` tenant pass `None`, and their answers are
//! byte-identical to before. Since `future/0214` every key the local door
//! lists carries a pointer, at every posture: [`ApprovalPointer::Unavailable`]'s
//! text where no human-in-loop pointer applies (the operator's Q5 ruling,
//! 2026-11-04).
//!
//! gortyn/6.4c (P6-22, Q13): with the hook filled at an enforcing posture,
//! the listed keys come in THREE TIERS — keys only standing records cover,
//! then keys both cover, then keys only allowances cover — in upstream order
//! within a tier. A preference, not a guarantee: a stock client tends to try
//! a key that needs no sheet first, while the verifier's standing-first rule
//! is what holds per request. Under `advisory` the upstream order stands.

use crate::fingerprint::Fingerprint;
use crate::framing::encode_frame;
use crate::message::reply;
use crate::wire::{Reader, WireError, Writer};

/// OpenSSH's `MAX_AGENT_IDENTITIES` (`authfd.c`): an answer announcing more
/// keys is refused outright, count word first.
pub const MAX_AGENT_IDENTITIES: u32 = 2048;

const CERT_SUFFIX: &[u8] = b"-cert-v01@openssh.com";

/// What the grant plane covers, as the daemon derives it from the installed
/// `ssh-signing` grants: the covered-key set and the enforcement posture.
/// Read fresh at every use — the daemon rebuilds it when the set changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage<'a> {
    /// Every `key_fingerprints` entry of every installed `ssh-signing` grant
    /// naming this seat, parsed. Membership is the whole test; order is
    /// irrelevant.
    pub keys: &'a [Fingerprint],
    /// `true` under `audit` posture: an uncovered key is listed (and counted
    /// in [`IdentitiesCounts::would_withhold`]) and a sign request for one
    /// still reaches the verdict, recorded as uncovered rather than refused.
    /// The daemon's verdict door collapses `audit` denials the same way; this
    /// flag keeps the broker from being the one point where `audit` refuses.
    pub advisory: bool,
    /// gortyn/6.2 (P6-7): the keys the door lists because a human-in-loop
    /// record covers them — standing coverage notwithstanding (a key standing
    /// for `sshsig` may need an allowance for `userauth`) — and the pointer
    /// their comment carries for THIS sandbox. The local door fills it
    /// (gortyn/6.4c, P6-22, which also orders the listing in three tiers) at
    /// EVERY posture — `Some` with no keys where nothing was read — so `Some`
    /// marks the local door, whose listed keys all carry a notice pointer
    /// (`future/0214`); the forwarding door and the `proxenos/ssh-agent/1` tenant
    /// keep it `None` for good (the tenant withholds human-in-loop keys,
    /// P6-19).
    pub approval: Option<ApprovalKeys<'a>>,
}

impl Coverage<'_> {
    /// Whether a grant covers `fp`: a standing one, or a human-in-loop one
    /// the door lists ([`Self::approval`]). A request naming an
    /// approval-covered key therefore reaches the verdict — which decides
    /// whether this sandbox may ask — and is never refused `key_not_covered`
    /// here (P6-22's second coverage read).
    pub fn covers(&self, fp: &Fingerprint) -> bool {
        self.keys.contains(fp)
            || self
                .approval
                .is_some_and(|approval| approval.keys.contains(fp))
    }

    /// A listed key's tier (P6-22, Q13): 0 when only standing records cover
    /// it, 1 when both kinds do, 2 when only a human-in-loop record does. All
    /// 0 unless the hook is filled and the posture enforces, so the upstream
    /// order stands for the tenant, the forwarding door and `off`/`audit`.
    fn tier(&self, fp: &Fingerprint) -> u8 {
        match self.approval {
            Some(approval) if !self.advisory && approval.keys.contains(fp) => {
                if self.keys.contains(fp) { 1 } else { 2 }
            }
            _ => 0,
        }
    }

    /// The comment a listed key carries: its fingerprint, then — on the
    /// LOCAL door only (the hook filled) — a pointer to the refusal notice.
    /// A key a human-in-loop record covers at an enforcing posture carries
    /// this sandbox's [`ApprovalPointer`] (gortyn/6.2, P6-7); every other key,
    /// at every posture, carries [`ApprovalPointer::Unavailable`]'s text,
    /// because protocol restrictions refuse at all three postures and
    /// OpenSSH prints the comment in its sign-failure line when no
    /// `IdentityFile` names the key (`future/0214`, measured 2026-11-04; the
    /// operator's Q5 ruling). The forwarding door and the `proxenos/ssh-agent/1`
    /// tenant (`None`) keep the plain fingerprint: neither writes a notice.
    fn comment(&self, fp: &Fingerprint) -> String {
        match self.approval {
            Some(approval) if !self.advisory && approval.keys.contains(fp) => {
                format!("{fp} {}", approval.pointer.text())
            }
            Some(_) => format!("{fp} {}", ApprovalPointer::Unavailable.text()),
            None => fp.as_str().to_owned(),
        }
    }
}

/// The human-in-loop half of a [`Coverage`] (gortyn/6.2, P6-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalKeys<'a> {
    /// Every key a human-in-loop `ssh-signing` record naming this seat
    /// covers, parsed. Membership is the whole test.
    pub keys: &'a [Fingerprint],
    /// What those keys' comments tell this sandbox.
    pub pointer: ApprovalPointer,
}

/// The pointer a human-in-loop key's comment carries at `on` (gortyn/6.2,
/// P6-7): a claim about the KEY — "some uses may …" — so it stays true for
/// a key with mixed coverage, for an operation nothing covers, and for an
/// allowance a standing record fully shadows (R2-Q11); the notice file it
/// names carries the specific refusal. OpenSSH prints the comment inside
/// its sign-failure line (`sign_and_send_pubkey: signing failed for ED25519
/// "<comment>" from agent: agent refused operation`), which is how the one
/// line an agent reads points it at the reason. The texts are final as
/// measured by 6.0's G7 in the AVF and container guests (OpenSSH
/// 10.0p2): printed verbatim, `;` `:` `/` intact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalPointer {
    /// This sandbox can ask: its tag-28 axis is `prompt` and the seat has a
    /// factor enrolled.
    Askable,
    /// It cannot: axis `deny`, or no factor enrolled (O6).
    Unavailable,
}

impl ApprovalPointer {
    /// The one mapping from the sandbox's two facts to its pointer: askable
    /// iff the axis is `prompt` AND a factor is enrolled.
    pub fn for_sandbox(axis_prompt: bool, factor_enrolled: bool) -> Self {
        if axis_prompt && factor_enrolled {
            Self::Askable
        } else {
            Self::Unavailable
        }
    }

    /// The text after the fingerprint, exactly as G7 measured it.
    pub const fn text(self) -> &'static str {
        match self {
            Self::Askable => {
                "proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal"
            }
            Self::Unavailable => {
                "proxenos: some uses may not be available to this sandbox; why: \
                 /run/proxenos/agent-refusal"
            }
        }
    }
}

/// One `(blob, comment)` pair as the upstream listed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Identity<'a> {
    /// The public-key blob, exactly as the wire carried it.
    pub blob: &'a [u8],
    /// The upstream's comment — arbitrary bytes, never shown to the sandbox.
    pub comment: &'a [u8],
}

impl Identity<'_> {
    /// Whether the blob's leading algorithm name marks a certificate. A blob
    /// whose name does not even parse is not a certificate; it is hashed like
    /// any other and matches no grant.
    pub fn is_certificate(&self) -> bool {
        Reader::new(self.blob)
            .read_string()
            .is_ok_and(|name| name.ends_with(CERT_SUFFIX))
    }
}

/// Why an upstream identities answer was refused, or could not be answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IdentitiesError {
    /// A field did not decode, or bytes trailed the last pair.
    #[error("malformed identities answer: {0}")]
    Wire(WireError),
    /// The count word exceeds `MAX_AGENT_IDENTITIES`; nothing after it was
    /// read.
    #[error("identities answer announces {n} keys, over the 2048 cap")]
    TooManyIdentities {
        /// The refused count.
        n: u32,
    },
    /// The filtered answer would not fit in one frame. Reachable from an
    /// answer that itself arrived in one frame: every listed comment is
    /// rewritten to the 50-byte fingerprint (longer again with a pointer:
    /// the approval pointer, P6-7, and since `future/0214` a pointer on every
    /// key the LOCAL door lists, at every posture, ~90 bytes more each — the
    /// operator accepted the lower key count, 2026-11-04), so an upstream near
    /// the ceiling with shorter comments re-encodes past it (2048 P-256 keys
    /// with empty comments arrive in 229 KiB and would leave in 324 KiB on the
    /// tenant and forwarding doors, about 506 KiB on the local door with the
    /// 91-byte pointer each). A legitimate operator state, refused
    /// typed — the sandbox gets FAILURE for the whole list — never a panic.
    #[error("the filtered identities answer exceeds the frame ceiling")]
    AnswerOverCeiling,
}

impl IdentitiesError {
    /// The append-only detail string, relayed by
    /// [`crate::connection::UpstreamFailure`] when an upstream answer cannot
    /// be filtered.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wire(_) => "identities_malformed",
            Self::TooManyIdentities { .. } => "too_many_identities",
            Self::AnswerOverCeiling => "answer_over_ceiling",
        }
    }
}

/// How the upstream's list was partitioned. `listed + withheld +
/// withheld_certificates` is the upstream's count; `would_withhold ≤ listed`
/// and is nonzero only under `advisory`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IdentitiesCounts {
    /// Keys the sandbox was shown.
    pub listed: u32,
    /// Plain keys no grant covers, withheld (enforcing posture only).
    pub withheld: u32,
    /// Certificate blobs, withheld in every posture.
    pub withheld_certificates: u32,
    /// Plain keys no grant covers that were listed anyway because the
    /// posture is advisory.
    pub would_withhold: u32,
}

/// A filtered answer: the frame to send and the counts for the audit row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filtered {
    /// `IDENTITIES_ANSWER`, framed, ready for the sandbox.
    pub frame: Vec<u8>,
    /// The partition.
    pub counts: IdentitiesCounts,
}

/// Parse an `IDENTITIES_ANSWER` payload (the bytes after the type byte) into
/// its pairs. The count is judged before any pair is read; the grammar must
/// end exactly at the last pair.
pub fn parse_identities_answer(payload: &[u8]) -> Result<Vec<Identity<'_>>, IdentitiesError> {
    let mut reader = Reader::new(payload);
    let n = reader.read_u32().map_err(IdentitiesError::Wire)?;
    if n > MAX_AGENT_IDENTITIES {
        return Err(IdentitiesError::TooManyIdentities { n });
    }
    // No `with_capacity(n)`: the count is bounded, but the bytes behind it
    // are what decide how many entries exist.
    let mut identities = Vec::new();
    for _ in 0..n {
        let blob = reader.read_string().map_err(IdentitiesError::Wire)?;
        let comment = reader.read_string().map_err(IdentitiesError::Wire)?;
        identities.push(Identity { blob, comment });
    }
    reader.finish().map_err(IdentitiesError::Wire)?;
    Ok(identities)
}

/// Encode pairs as an `IDENTITIES_ANSWER` frame. The filter's output path,
/// and the shape a fake upstream answers with.
pub fn encode_identities_answer(identities: &[Identity<'_>]) -> Result<Vec<u8>, IdentitiesError> {
    let n = u32::try_from(identities.len()).map_err(|_| IdentitiesError::AnswerOverCeiling)?;
    let mut body = Writer::new();
    body.put_u32(n);
    for id in identities {
        body.put_string(id.blob);
        body.put_string(id.comment);
    }
    encode_frame(reply::IDENTITIES_ANSWER, &body.into_bytes())
        .map_err(|_| IdentitiesError::AnswerOverCeiling)
}

/// Filter the upstream's list by `coverage`: covered plain keys in upstream
/// order — or, with the approval hook at an enforcing posture, in P6-22's
/// three tiers (standing only, mixed, allowance only), upstream order within
/// each — every comment rewritten to the key's fingerprint (plus the
/// approval pointer on a human-in-loop key when the posture enforces,
/// P6-7), certificates withheld, uncovered keys withheld or (advisory)
/// listed and counted.
pub fn filter(
    identities: &[Identity<'_>],
    coverage: &Coverage<'_>,
) -> Result<Filtered, IdentitiesError> {
    let mut counts = IdentitiesCounts::default();
    // The comment strings must outlive the borrowed pairs handed to the
    // encoder, so they are computed first and borrowed after.
    let mut kept: Vec<(u8, &[u8], String)> = Vec::new();
    for id in identities {
        if id.is_certificate() {
            counts.withheld_certificates += 1;
            continue;
        }
        let fp = Fingerprint::of_blob(id.blob);
        let covered = coverage.covers(&fp);
        if !covered {
            if coverage.advisory {
                counts.would_withhold += 1;
            } else {
                counts.withheld += 1;
                continue;
            }
        }
        counts.listed += 1;
        kept.push((coverage.tier(&fp), id.blob, coverage.comment(&fp)));
    }
    // Stable: upstream order within a tier, and no move at all while every
    // tier is 0.
    kept.sort_by_key(|(tier, ..)| *tier);
    let listed: Vec<Identity<'_>> = kept
        .iter()
        .map(|(_, blob, comment)| Identity {
            blob,
            comment: comment.as_bytes(),
        })
        .collect();
    let frame = encode_identities_answer(&listed)?;
    Ok(Filtered { frame, counts })
}
