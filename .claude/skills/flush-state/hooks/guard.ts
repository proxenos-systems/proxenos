// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// The two decisions of /flushcompact's guard, with no engine in them, so CI
// can run their tests (.claude/hooks/flushcompact-guard.test.ts, `bun test`)
// where no `claude` binary is: what the flush's last reply reports, and
// whether the file it names is evidence of that flush.  register.ts makes the
// engine calls between them.

// Some filesystems keep coarse timestamps (FAT: two seconds, HFS+: one), which
// can put a write made during the flush turn slightly before the turn's start.
// Such a stamp falls on a whole second, so only a whole-second stamp gets the
// slack: a precise one (APFS, ext4, NTFS) is compared with the start as it is,
// and a write from the end of the turn before the flush does not pass.
export const MTIME_SLACK_MS = 2000

const REPORT = /^[\s>*`_-]*(NOT FLUSHED|FLUSHED):\s*(.*?)[\s*`_]*$/

export type Verdict = { path: string; why?: undefined } | { why: string; path?: undefined }

/** The file the flush says it wrote, or why its reply allows no compaction. */
export const reportedPath = (reply: string): Verdict => {
  for (const line of reply.split('\n').reverse()) {
    const found = REPORT.exec(line)
    if (!found) continue
    const detail = (found[2] ?? '').trim()
    if (found[1] !== 'FLUSHED') return { why: `the flush wrote nothing (${detail || 'no reason given'})` }
    const path = detail.replace(/^["'`]+|["'`]+$/g, '')

    return path ? { path } : { why: 'the FLUSHED line names no file' }
  }

  return { why: 'the flush did not end with a FLUSHED line' }
}

/** Why `stat` is not evidence of a flush that started at `flushStartedAt`, or undefined when it is. */
export const notWrittenWhy = (
  path: string,
  stat: { kind: string; mtimeMs: number } | undefined,
  flushStartedAt: number,
): string | undefined => {
  if (!stat || stat.kind !== 'file') return `${path} is not a readable file`
  const slack = stat.mtimeMs % 1000 === 0 ? MTIME_SLACK_MS : 0
  if (stat.mtimeMs < flushStartedAt - slack) return `${path} was not written during the flush`

  return undefined
}
