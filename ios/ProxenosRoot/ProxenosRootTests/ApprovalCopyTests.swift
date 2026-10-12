// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The approval screen's summary copy (release-readiness T3 pass 1): the
// operator's words of 2026-10-12 (`wording-rr-t3.md` W2, W3, W6, W7), pinned
// so a quiet edit to what the approver reads fails here.

import Foundation
import Testing

@testable import ProxenosRoot

struct BaselineHealthCopy {
    @Test func eachStateReadsAsRuled() {
        let intact = BaselineHealth.intact(lastSignedEpoch: 11, memberCount: 5)
        #expect(intact.title == "Baseline intact")
        #expect(intact.line == "Epoch 11, 5 members — will sign epoch 12.")

        let recovered = BaselineHealth.recovered(lastSignedEpoch: 11)
        #expect(recovered.title == "Baseline recovered")
        #expect(
            recovered.line
                == "Epoch 11 was recovered from its anchor; the member list was not. "
                + "Only an all-new request (an identity reset) can sign.")

        #expect(BaselineHealth.lost.title == "Baseline lost")
        #expect(
            BaselineHealth.lost.line
                == "This phone has no record of what it last signed. "
                + "Only an all-new request (an identity reset) can sign.")

        #expect(BaselineHealth.unreadable.title == "Baseline unreadable")
        #expect(
            BaselineHealth.unreadable.line
                == "This phone can't read what it last signed. "
                + "Only an all-new request (an identity reset) can sign.")
    }

    /// The engine's refusal is stated on every path without a stored
    /// baseline, exactly once, and never on the intact path.
    @Test func theAllNewRefusalAppearsOncePerLossState() {
        for state in [BaselineHealth.recovered(lastSignedEpoch: 3), .lost, .unreadable] {
            #expect(state.line.components(separatedBy: BaselineHealth.allNewOnly).count == 2)
        }
        #expect(
            !BaselineHealth.intact(lastSignedEpoch: 3, memberCount: 1).line
                .contains(BaselineHealth.allNewOnly))
    }

    @Test func theRestoreBadgeReadsAsRuled() {
        #expect(RestoreBadge.title == "Restored from a backup?")
        #expect(
            RestoreBadge.line
                == "Enter the fleet's installed epoch and grant-set sequence, read from a "
                + "seat you trust. The app never guesses.")
        #expect(RestoreBadge.details.contains("the app never guesses"))
        #expect(RestoreBadge.details.contains("stale tombstones and a stale grant record"))
    }
}

struct MemberCertValidityCopy {
    /// 2026-10-12 00:00 UTC.
    private let now = Date(timeIntervalSince1970: 1_791_763_200)

    @Test func theLineNamesTheSignersWindowAndItsEnd() {
        #expect(
            memberCertValidityLine(validitySeconds: 30 * 86_400, now: now)
                == "Member certificates: valid 30 days, until 2026-11-11 (UTC).")
        #expect(
            memberCertValidityLine(validitySeconds: 90 * 86_400, now: now)
                == "Member certificates: valid 90 days, until 2027-01-10 (UTC).")
    }

    /// The screen reads the signer's own constant, so a change there (0130
    /// on the beta branch) moves the line with no copy edit.
    @Test func theScreenUsesTheSignersConstant() {
        let days = CeremonyEngine.defaultValiditySeconds / 86_400
        #expect(
            memberCertValidityLine(
                validitySeconds: CeremonyEngine.defaultValiditySeconds, now: now
            ).hasPrefix("Member certificates: valid \(days) days, until "))
    }
}

struct ErrorCodeDerivation {
    @Test func aPayloadFreeCaseIsTypeDotCase() {
        #expect(errorCode(CeremonyError.restoreUnreconciled) == "CeremonyError.restoreUnreconciled")
    }

    @Test func aPayloadCaseDropsItsPayload() {
        #expect(errorCode(CeremonyError.alreadySigned(epoch: 2)) == "CeremonyError.alreadySigned")
    }

    /// Two nested enums share the name `Failure`; the code keeps them apart.
    @Test func nestedTypesKeepTheirParent() {
        #expect(
            errorCode(EntitlementClient.Failure.malformedResponse)
                == "EntitlementClient.Failure.malformedResponse")
        #expect(
            errorCode(SubscribeBind.Failure.badNonceLength(16))
                == "SubscribeBind.Failure.badNonceLength")
    }

    @Test func aForeignErrorKeepsItsQualifiedTypeName() {
        struct Opaque: Error {}
        #expect(errorCode(Opaque()).hasSuffix("Opaque"))
        #expect(errorCode(Opaque()).contains("ProxenosRootTests"))
    }

    @Test func thePresentedErrorCarriesTheDesignedMessage() {
        let presented = PresentedError(CeremonyError.restoreUnreconciled)
        #expect(presented.code == "CeremonyError.restoreUnreconciled")
        #expect(presented.message == presentableDescription(CeremonyError.restoreUnreconciled))
        #expect(PresentedError(message: "x").code == nil)
    }
}

/// The engine's twin of the restore badge (W2): reached only if the UI gate
/// and the engine ever disagree, so it states the refusal and the fix in
/// full and leaves the long explanation to the badge's Details sheet.
struct RestoreRefusalCopy {
    @Test func theEngineTwinReadsAsRuled() {
        #expect(
            presentableDescription(CeremonyError.restoreUnreconciled)
                == "Signing refused: this phone was likely restored from a backup (or its "
                + "passcode was removed), so its records may be stale. Enter the fleet's "
                + "installed epoch and grant-set sequence, read from a seat you trust (its "
                + "Fleet and Grants panes). The app never guesses.")
    }
}

/// The subscription screen's dismissal (the operator's rule of 2026-10-12:
/// OK clears the error, and a later failure still shows): a dismissal clears
/// only the failure it names, so one that arrives while the sheet is going
/// away is shown, even with the same message.
@MainActor
struct SubscriptionErrorDismissal {
    @Test func aStaleDismissalLeavesTheNewerFailure() {
        let store = SubscriptionStore()
        store.recordFailure("bind failed")
        let shown = store.lastErrorID
        store.recordFailure("bind failed")
        #expect(store.lastErrorID != shown)

        store.dismissError(id: shown)
        #expect(store.lastError == "bind failed")

        store.dismissError(id: store.lastErrorID)
        #expect(store.lastError == nil)
    }
}
