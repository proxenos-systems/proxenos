# owed/release-readiness/t14/08 — Apple's privacy file declares data that the production app does not collect

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** Before the first submission of LLM Root to the App Store.
> **Filed:** 2026-12-27 — #1138's review; number assigned by the orchestrator

## The gap

`PrivacyInfo.xcprivacy` says that the app collects purchase history and a user ID, both for the subscription. The beta app offers the subscription, so there it is right. The production app does not (`RelaySales.offered`), makes no request to the entitlement service, and collects neither. Both apps are built with the one file.

## Bounds

What Apple's pages say, read on 2026-12-27:

- The file records the data "that your app or third-party SDK collects" ([privacy manifests](https://developer.apple.com/documentation/bundleresources/describing-data-use-in-privacy-manifests)). "Collect" means sending data off the device and keeping it longer than the request needs ([app privacy details](https://developer.apple.com/app-store/app-privacy-details/)).
- The privacy answers in App Store Connect must "reflect the data collected only from that app version" that is on the App Store ([manage app privacy](https://developer.apple.com/help/app-store-connect/manage-app-information/manage-app-privacy/)).

No sentence of Apple's was found on whether a file that declares too much does harm. Nothing was changed in App Store Connect.

## Candidate fix

Before the first submission, the file and the answers in App Store Connect say the same, and both fit the version that is submitted. The likely way is a file for each app, chosen by the build configuration. The change that starts a sale in production puts the two entries back.

**2026-12-31: a file for each app.** Each app now has its own file, and the build configuration picks it (`EXCLUDED_SOURCE_FILE_NAMES` in the project). With that line taken out of the Release configuration an unsigned build stopped ("Multiple commands produce", 2026-12-30). The production app's declares no collected data; the beta app's is the old one, unchanged. Both name the one group of system calls that needs a reason, file timestamps (`C617.1`): the app reads the dates of its own files, and Rust's library can ask for the size of a file. A unit test compares the production app's file with `RelaySales.offered`, and `ios/tools/archive.sh` refuses an archive or `.ipa` that holds another file than its own app's.

**Still owed:** the answer in App Store Connect for the production app, "No, we do not collect data from this app". The operator enters and publishes it before the first submission.
